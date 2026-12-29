use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::computer::CommandToolName;
use protocol::event::diagnostic::LoginError;
use protocol::mcp;
use protocol::model::{AskKey, SessionId};
use protocol::worker::agent_calls::{ANSWER_WITHIN, BROWSER_WITHIN};
use protocol::worker::aws::{SIGN_WITHIN, SignedForAws};
use protocol::worker::{
    AskForToolAccess, BrowserAnswer, ForwardMcp, ProxiedServer, ReadToolFiles, RenewAgentLogin, RenewToolServer,
    RenewedLogin, TOOL_FILE_TRANSFER, ToolAccess, UseBrowser,
};
use rrpc::{Call, Command, Error, Message};
use tokio::sync::watch;
use tokio::time::Instant;

use super::super::Caller;
use crate::HubLinkV7;

/// What the worker and its running agents ask of whichever hub is connected.
pub(crate) struct HubCalls {
    /// `None` between connections.
    links: watch::Receiver<Option<HubLinkV7>>,
    forwarded: Mutex<HashMap<(SessionId, AskKey), Forwarded>>,
}

/// The hub can request files until it answers the tool call.
struct Forwarded {
    worktree: PathBuf,
    reading: bool,
}

/// Why the hub's answer didn't come, unlike the hub refusing, which is its answer.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Unheard {
    #[error("the worker lost its hub")]
    Gone,
    #[error("the connection was lost and the hub may already have done that")]
    Uncertain,
    #[error("the hub didn't answer within {0:?}")]
    Late(Duration),
    #[error("{0}")]
    Failed(Error),
}

impl From<Unheard> for ApiError {
    fn from(unheard: Unheard) -> Self {
        Self::new(ErrorCode::Unavailable, unheard.to_string())
    }
}

type Heard<T> = Result<Result<T, ApiError>, Unheard>;

impl HubCalls {
    pub(crate) fn new(links: watch::Receiver<Option<HubLinkV7>>) -> Self {
        Self { links, forwarded: Mutex::default() }
    }

    /// The connection an action has to keep from the moment it's asked for, if there's one.
    pub(in crate::tools) fn link(&self) -> Option<HubLinkV7> {
        self.links.borrow().clone().filter(HubLinkV7::is_current)
    }

    pub(in crate::tools) async fn forward(&self, caller: &Caller, request: ForwardMcp) -> Heard<mcp::Response> {
        let call = |link: &HubLinkV7| link.calls.forward_mcp(caller.session_id.clone(), caller.run, request.clone());
        if request.calls(CommandToolName::Run.name()) {
            return self.once(ANSWER_WITHIN, call).await;
        }

        let key = (caller.session_id.clone(), request.key.clone());
        let forwarded = Forwarded { worktree: caller.worktree.clone(), reading: false };
        self.forwarded.lock().insert(key.clone(), forwarded);
        let pending = Forget { calls: self, key };
        let within = request.answer_within();
        let deadline = Instant::now() + within;
        let calling = self.answered(deadline + TOOL_FILE_TRANSFER, call);
        tokio::pin!(calling);
        if let Ok(heard) = tokio::time::timeout_at(deadline, &mut calling).await {
            return heard;
        }
        // Reading files is part of the call. Allow for it once, even across hubs.
        if !self.forwarded.lock().get(&pending.key).is_some_and(|call| call.reading) {
            return Err(Unheard::Late(within));
        }
        tokio::time::timeout_at(deadline + TOOL_FILE_TRANSFER, calling)
            .await
            .unwrap_or(Err(Unheard::Late(within + TOOL_FILE_TRANSFER)))
    }

    /// Only a call that's still outstanding can have its files read. A new run may already have replaced its caller.
    pub(in crate::tools) fn worktree_for(&self, request: &ReadToolFiles) -> Option<PathBuf> {
        let mut calls = self.forwarded.lock();
        let forwarded = calls.get_mut(&(request.session_id.clone(), request.key.clone()))?;
        forwarded.reading = true;
        Some(forwarded.worktree.clone())
    }

    pub(in crate::tools) async fn use_browser(&self, caller: &Caller, request: UseBrowser) -> Heard<BrowserAnswer> {
        let call = |link: &HubLinkV7| link.calls.use_browser(caller.session_id.clone(), caller.run, request.clone());
        if request.tool.changes() {
            self.once(BROWSER_WITHIN, call).await
        } else {
            self.within(BROWSER_WITHIN, call).await
        }
    }

    /// A replacement hub can't tell whether the last one clicked or ran a command on another computer.
    async fn once<T: Message>(
        &self,
        within: Duration,
        call: impl FnOnce(&HubLinkV7) -> Command<Result<T, ApiError>>,
    ) -> Heard<T> {
        let link = self.link().ok_or(Unheard::Gone)?;
        let command = call(&link).until((Instant::now() + within).into_std());
        let lost = |error, lost| if error == Error::Disconnected { lost } else { Unheard::Failed(error) };
        let answer = command.enqueue().map_err(|error| lost(error, Unheard::Gone))?;
        answer.await.map_err(|error| {
            if error == Error::Timeout { Unheard::Late(within) } else { lost(error, Unheard::Uncertain) }
        })
    }

    pub(in crate::tools) async fn renew_tool_server(
        &self,
        caller: &Caller,
        request: RenewToolServer,
    ) -> Result<ProxiedServer, ApiError> {
        let call =
            |link: &HubLinkV7| link.calls.renew_tool_server(caller.session_id.clone(), caller.run, request.clone());
        self.within(ANSWER_WITHIN, call).await?
    }

    pub(in crate::tools) async fn ask_for_tool_access(
        &self,
        caller: &Caller,
        request: AskForToolAccess,
    ) -> Result<ToolAccess, ApiError> {
        let call =
            |link: &HubLinkV7| link.calls.ask_for_tool_access(caller.session_id.clone(), caller.run, request.clone());
        self.within(ANSWER_WITHIN, call).await?
    }

    pub(crate) async fn renew_login(
        &self,
        chat: &SessionId,
        request: RenewAgentLogin,
    ) -> Result<RenewedLogin, LoginError> {
        let call = |link: &HubLinkV7| link.calls.renew_agent_login(chat.clone(), request.clone());
        match self.within(ANSWER_WITHIN, call).await {
            Ok(Ok(login)) => Ok(login),
            Ok(Err(error)) if is_about_the_account(error.code) => Err(LoginError::Account),
            Ok(Err(_)) | Err(Unheard::Failed(_)) => Err(LoginError::Renewal),
            Err(Unheard::Late(_)) => Err(LoginError::Timeout),
            Err(Unheard::Gone | Unheard::Uncertain) => Err(LoginError::Unreachable),
        }
    }

    /// For whatever in the workspace needs it, so it names no chat.
    pub(crate) async fn sign_for_aws(&self) -> Heard<SignedForAws> {
        self.within(SIGN_WITHIN, |link| link.workloads.sign_for_aws()).await
    }

    async fn within<T: Message, Owner: Send + 'static>(
        &self,
        within: Duration,
        call: impl Fn(&HubLinkV7) -> Call<Result<T, ApiError>, Owner>,
    ) -> Heard<T> {
        let answered = self.answered(Instant::now() + within, call);
        tokio::time::timeout(within, answered).await.unwrap_or(Err(Unheard::Late(within)))
    }

    /// Asks again on each new connection until one answers, so only for a call that's safe to repeat.
    async fn answered<T: Message, Owner: Send + 'static>(
        &self,
        deadline: Instant,
        call: impl Fn(&HubLinkV7) -> Call<Result<T, ApiError>, Owner>,
    ) -> Heard<T> {
        let mut links = self.links.clone();
        loop {
            let link = links.wait_for(|link| link.as_ref().is_some_and(HubLinkV7::is_current)).await;
            let link = link.map_err(|_| Unheard::Gone)?.clone().ok_or(Unheard::Gone)?;
            match call(&link).until(deadline.into_std()).await {
                Ok(answer) => return Ok(answer),
                Err(Error::Disconnected) => links.changed().await.map_err(|_| Unheard::Gone)?,
                Err(error) => return Err(Unheard::Failed(error)),
            }
        }
    }
}

fn is_about_the_account(code: ErrorCode) -> bool {
    matches!(code, ErrorCode::Conflict | ErrorCode::NotFound | ErrorCode::Unauthorized)
}

/// However the call ends, including when its agent stops waiting.
struct Forget<'a> {
    calls: &'a HubCalls,
    key: (SessionId, AskKey),
}

impl Drop for Forget<'_> {
    fn drop(&mut self) {
        self.calls.forwarded.lock().remove(&self.key);
    }
}
