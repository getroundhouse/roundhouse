//! What a chat's worker needs before each prompt it's sent: the prompt's files, and what to launch an agent with if
//! none is running by the time the prompt gets there.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use protocol::attachment::{Attachment, AttachmentFile};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::diagnostic::{LoginSource, SuppliedLogin};
use protocol::model::{AgentKind, Session, SessionId, WorkspaceId};
use protocol::worker::preparation::{ChatPreparation, LaunchInputs, PreparationClient, PrepareRefusal};

use crate::error::internal;
use crate::hub::{Hub, WorkerLinkV7};
use crate::logins::{Handed, Launching, NO_ACCOUNT_TO_SPARE};
use crate::store::{LaunchLogin, SessionLogin};
use crate::worker_link::WorkerLinkId;

/// Across every chat, since one can close and open again while its worker's connection goes on.
static REVISIONS: AtomicU64 = AtomicU64::new(1);

/// What the chat is about to send.
pub(crate) struct ToPrepare {
    pub(crate) chat: SessionId,
    /// A chat changes agent as the prompt goes, so its record can still name another.
    pub(crate) agent: AgentKind,
    pub(crate) files: Vec<Attachment>,
}

impl Hub {
    /// Has the worker at the other end of `link` ready, and says which login a launch would use, to be recorded with
    /// its run before it's sent. The worker keeps only a chat's last preparation. Safe to drop and repeat.
    ///
    /// Whatever keeps an agent from being launched goes to the worker as the reason, since the prompt can still join
    /// one that's running. `Unavailable` if the worker can't be asked now. Any other error is the prompt's, such as a
    /// file that's gone.
    pub(crate) async fn prepare_chat(
        self: &Arc<Self>,
        link: WorkerLinkId,
        asked: &ToPrepare,
    ) -> Result<LaunchLogin, ApiError> {
        let ToPrepare { chat, agent, files } = asked;
        let agent = *agent;
        // First, so a preparation that was dropped can't replace this one.
        let revision = REVISIONS.fetch_add(1, Ordering::Relaxed);
        let link = &self.held_link(link).ok_or_else(|| unreachable(&"its connection has ended"))?;
        let session = self.session_get(chat.clone()).await?;
        let files = self.placed(&session.workspace_id, chat, files).await?;
        let on = if session.agent == agent {
            SessionLogin::of(session.account_source, session.account.as_ref())
        } else {
            SessionLogin::NoneYet
        };
        let handed = self.launching(agent, on.clone()).await;
        let no_account_to_spare = matches!(handed, Ok(Launching::NoAccountToSpare));
        let handed = handed.and_then(|launching| match launching {
            Launching::Handed(handed) => Ok(Some(handed)),
            Launching::Ambient => Ok(None),
            Launching::NoAccountToSpare => Err(ApiError::new(ErrorCode::Conflict, NO_ACCOUNT_TO_SPARE)),
        });
        let mut supplied = SuppliedLogin { source: LoginSource::Machine, expires_at_ms: None };
        let (launch, given) = match handed {
            Err(e) => (Err(e.message), None),
            Ok(handed) => {
                let given = handed.as_ref().map(|handed| {
                    supplied = handed.supplied;
                    (handed.account.clone(), handed.placed)
                });
                match self.launch_inputs(link, &session, agent, handed).await {
                    Err(e) if e.code == ErrorCode::Unavailable => return Err(e),
                    inputs => (inputs.map_err(|e| e.message), given),
                }
            }
        };
        let client: PreparationClient = link.rpc().map_err(|e| unreachable(&e))?.into();
        let preparation = ChatPreparation { revision, agent, launch, files };
        match client.prepare(chat.clone(), preparation).await {
            Ok(Ok(())) => Ok(LaunchLogin { on, given, supplied, no_account_to_spare }),
            Ok(Err(PrepareRefusal::Superseded | PrepareRefusal::Stopping)) => Err(unreachable(&"it has moved on")),
            Err(e) => Err(unreachable(&e)),
        }
    }

    async fn placed(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        chat: &SessionId,
        files: &[Attachment],
    ) -> Result<Vec<AttachmentFile>, ApiError> {
        if files.is_empty() { Ok(Vec::new()) } else { self.place_attachments(chat, workspace, files).await }
    }

    async fn launch_inputs(
        &self,
        link: &WorkerLinkV7,
        session: &Session,
        agent: AgentKind,
        login: Option<Handed>,
    ) -> Result<LaunchInputs, ApiError> {
        let (workspace, cwd) = self.ready_workspace(&session.workspace_id).await?.into_parts();
        let mut env = self.workspace_env(&workspace).await?;
        env.push(("CONDUCTOR_SESSION_ID".to_string(), session.id.to_string()));
        let (_, tools_token) = link.tools_for(&workspace.id, &session.id).await.map_err(|e| {
            if e == rrpc::Error::Unauthorized {
                internal("the worker doesn't serve this chat's workspace")
            } else if e == rrpc::Error::Unavailable {
                ApiError::new(ErrorCode::Worker, "the workspace's worker couldn't serve its tools")
            } else {
                unreachable(&e)
            }
        })?;
        Ok(LaunchInputs {
            cwd,
            env,
            cli_source: self.cli_source(&workspace.id, agent).await?,
            login: login.map(|handed| handed.login),
            tools_token,
            repository: self.github_repository_of(&workspace).await?,
            browser: self.browser.is_on(),
            computer: self.computer_on(),
            codex_apps: agent == AgentKind::Codex && self.codex_apps_on(),
        })
    }
}

fn unreachable(why: &dyn std::fmt::Display) -> ApiError {
    ApiError::new(ErrorCode::Unavailable, format!("the workspace's worker couldn't be asked: {why}"))
}
