use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Session, SessionId, ToolUseId, Wait, WaitEnd, WaitEnded, WaitId, WorkspaceId};
use protocol::worker::WaitAnswer;
use tracing::{error, info, warn};

use super::super::Hub;

/// Well within the minute a worker waits for its hub to answer an ask, so a wait is never recorded after the agent that
/// asked for it has stopped waiting to hear of it, which would leave it for nobody.
pub(super) const START_WITHIN: Duration = Duration::from_secs(40);

impl Hub {
    pub(crate) async fn started_by(
        &self,
        session_id: &SessionId,
        call: Option<&ToolUseId>,
    ) -> Result<Option<Wait>, ApiError> {
        let Some(call) = call.cloned() else { return Ok(None) };
        let session_id = session_id.clone();
        self.blocking(move |store| store.wait_of_call(&session_id, &call)).await
    }

    pub(crate) async fn wait_of(&self, session_id: &SessionId, id: WaitId) -> Result<WaitAnswer, ApiError> {
        let wait = self.own_wait(session_id, id).await?;
        self.with_pull_request(wait).await
    }

    pub(crate) async fn cancel_wait(&self, session_id: &SessionId, id: WaitId) -> Result<WaitAnswer, ApiError> {
        let mut wait = self.own_wait(session_id, id).await?;
        if wait.ended.is_none() {
            let (id, ended) = (wait.id.clone(), WaitEnded { at_ms: self.now_ms(), how: WaitEnd::Cancelled });
            match self.blocking(move |store| store.end_wait(&id, ended)).await? {
                Some(cancelled) => {
                    info!(name: "wait.cancelled", wait = %cancelled.id, "An agent cancelled its wait");
                    self.wait_reads_settled().await;
                    self.announce_chat_of(&cancelled).await;
                    wait = self.own_wait(session_id, cancelled.id).await?;
                }
                // A read ended it meanwhile.
                None => wait = self.own_wait(session_id, wait.id).await?,
            }
        }
        self.with_pull_request(wait).await
    }

    pub(crate) async fn session_call_off_wait(
        self: &Arc<Self>,
        id: SessionId,
        wait: WaitId,
    ) -> Result<Session, ApiError> {
        self.live_session(&id).await?.call_off_wait(wait).await
    }

    /// Calls off every wait of the workspace, so none ending meanwhile starts an agent in a worktree that's about to
    /// go.
    pub(crate) async fn call_off_waits_of(&self, workspace_id: &WorkspaceId) -> Result<(), ApiError> {
        let (id, at_ms) = (workspace_id.clone(), self.now_ms());
        let called_off = self.blocking(move |store| store.call_off_workspace_waits(&id, at_ms)).await?;
        self.wait_reads_settled().await;
        for wait in called_off {
            info!(
                name: "wait.called_off_by_archive",
                wait = %wait.id,
                workspace_id = %workspace_id,
                "Archiving its workspace called off a wait"
            );
            self.announce_chat_of(&wait).await;
        }
        Ok(())
    }

    pub(super) async fn own_wait(&self, session_id: &SessionId, id: WaitId) -> Result<Wait, ApiError> {
        let wait = self.blocking(move |store| store.wait(&id)).await?;
        if wait.session_id != *session_id {
            return Err(ApiError::new(ErrorCode::NotFound, format!("this chat has no wait {}", wait.id)));
        }
        Ok(wait)
    }

    /// Starts `wait`, or finds the one an earlier try of the same call started, and tells clients of its chat.
    pub(in crate::hub) async fn start_wait_told(&self, wait: Wait) -> Result<Wait, ApiError> {
        let wait = self.start_wait(wait).await?;
        self.announce_chat_of(&wait).await;
        Ok(wait)
    }

    pub(super) async fn announce_chat_of(&self, wait: &Wait) {
        if let Err(e) = self.announce_session(wait.session_id.clone()).await {
            error!(
                name: "wait.change_untold",
                session_id = %wait.session_id,
                error = %e,
                "Couldn't announce a change to a chat's wait"
            );
        }
    }

    pub(super) async fn with_pull_request(&self, wait: Wait) -> Result<WaitAnswer, ApiError> {
        let wait = self.as_read(wait);
        let pull_request = match &wait.watch {
            Some(_) => None,
            None => self.known_of(&self.workspace(&wait.workspace_id).await?).and_then(|found| found.pull_request),
        };
        Ok(WaitAnswer { wait, pull_request })
    }

    /// The worker that read the pull request is kept for it, rather than stopped as one started only for a read is,
    /// since the agent can only pick its task up again where its tools were. *Unconfirmed:* without asking.
    pub(super) async fn wake_for(self: &Arc<Self>, wait: &Wait) {
        let _kept = self.existing_worker(&wait.workspace_id);
        match self.live_session(&wait.session_id).await {
            Ok(session) => session.wake_agent(),
            Err(e) => {
                warn!(
                    name: "wait.agent_not_woken",
                    session_id = %wait.session_id,
                    error = e.message,
                    "Couldn't wake the agent whose wait ended"
                );
            }
        }
    }
}
