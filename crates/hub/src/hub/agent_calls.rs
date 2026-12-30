//! Answers what a running agent needs from the hub. Its worker asks, and gets an answer only for the run the chat is
//! on, over the connection the chat uses, in the workspace the worker is for.

use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::mcp;
use protocol::model::{ChatId, RunId};
use protocol::worker::agent_calls::AgentCalls;
use protocol::worker::computer::Permission;
use protocol::worker::v8::RPC_TIMEOUT;
use protocol::worker::{
    AskForToolAccess, BrowserAnswer, ForwardMcp, ProxiedServer, RenewAgentLogin, RenewToolServer, RenewedLogin,
    ToolAccess, UseBrowser,
};
use rrpc::{Context, HandlerResult};
use tokio::time::{Instant, timeout_at};
use tracing::{Instrument as _, error_span};

use super::Hub;
use super::worker_v8::Service;
use crate::browser_sessions::{BrowserCall, NotACall};
use crate::scheduling::RunCaller;
use crate::store::WorkerScope;
use crate::worker_link::WorkerLinkId;

const BOUND_WITHIN: Duration = Duration::from_secs(30);

/// Leaves time for the answer to arrive before the worker gives up, after [`RPC_TIMEOUT`].
const COMPUTER_WITHIN: Duration = Duration::from_secs(2);
const _: () = assert!(COMPUTER_WITHIN.as_secs() < RPC_TIMEOUT.as_secs());

impl Hub {
    pub(super) async fn computer_permission(
        &self,
        scope: WorkerScope,
        link: WorkerLinkId,
        chat: &ChatId,
        run: RunId,
    ) -> Permission {
        match scope {
            WorkerScope::Workspace(_) => {}
            WorkerScope::WithoutWorkspace => return Permission::Unsupported,
            WorkerScope::ChatUnavailable => return Permission::ChatUnavailable,
        }
        if !self.is_live(chat, RunCaller { link, run, observed: None }, Instant::now() + COMPUTER_WITHIN).await {
            return Permission::ChatUnavailable;
        }
        // Last, so turning it off counts even while the chat was being checked.
        if self.computer_on() { Permission::Allowed } else { Permission::Disabled }
    }

    /// For a chat already found to be open in the worker's workspace. Its worker's connection opens every chat with a
    /// run, so this only waits for that.
    async fn is_live(&self, chat: &ChatId, caller: RunCaller, deadline: Instant) -> bool {
        let live = async { self.schedulers.once_resident(chat).await.is_live(caller).await };
        timeout_at(deadline, live).await.unwrap_or(false)
    }
}

impl Service {
    async fn answer<T: Send, F: Future<Output = Result<T, ApiError>> + Send>(
        &self,
        cx: Context,
        chat: ChatId,
        run: RunId,
        observed: Option<u64>,
        work: impl FnOnce(Arc<Hub>, super::ChatKey, RunCaller) -> F + Send,
    ) -> HandlerResult<Result<T, ApiError>> {
        let span = error_span!("agent_call", chat_id = %chat, run = run.get());
        async {
            let (peer, caller) = (&self.0, RunCaller { link: self.0.id, run, observed });
            let deadline = cx.deadline().min(std::time::Instant::now() + BOUND_WITHIN);
            let (_, scope) = peer.current(deadline, Some(chat.clone())).await?;
            let unavailable = || ApiError::new(ErrorCode::Unavailable, "this agent is no longer the chat's");
            let WorkerScope::Workspace(workspace_id) = scope else { return cx.reply(Err(unavailable())) };
            if !peer.hub.is_live(&chat, caller, deadline.into()).await {
                return cx.reply(Err(unavailable()));
            }
            peer.connected()?;
            let chat = super::ChatKey { workspace_id, chat_id: chat };
            let answer = work(peer.hub.clone(), chat, caller).await;
            cx.reply(answer)
        }
        .instrument(span)
        .await
    }
}

impl AgentCalls for Service {
    async fn forward_mcp(
        &self,
        cx: Context,
        chat: ChatId,
        run: RunId,
        request: ForwardMcp,
    ) -> HandlerResult<Result<mcp::Response, ApiError>> {
        let observed = request.is_tool_call().then_some(request.turn).flatten();
        // A tool can start a workspace, whose future is large.
        let work = |hub: Arc<Hub>, chat, caller| {
            Box::pin(async move { Ok(super::tools::answer(&hub, chat, caller, request).await) })
        };
        self.answer(cx, chat, run, observed, work).await
    }

    async fn use_browser(
        &self,
        cx: Context,
        chat: ChatId,
        run: RunId,
        UseBrowser { tool, key }: UseBrowser,
    ) -> HandlerResult<Result<BrowserAnswer, ApiError>> {
        let work = |hub: Arc<Hub>, chat: super::ChatKey, _| async move {
            match BrowserCall::of(tool) {
                Ok(call) => Ok(hub.browser.use_tool(&chat.workspace_id, &chat.chat_id, call, key).await),
                Err(NotACall::Answered(answer)) => Ok(answer),
                Err(NotACall::Unknown) => Err(hub.unsupported(None)),
            }
        };
        self.answer(cx, chat, run, None, work).await
    }

    async fn renew_tool_server(
        &self,
        cx: Context,
        chat: ChatId,
        run: RunId,
        request: RenewToolServer,
    ) -> HandlerResult<Result<ProxiedServer, ApiError>> {
        let work = |hub: Arc<Hub>, chat: super::ChatKey, _| async move {
            let project = hub.project_with(&chat.workspace_id, &request.server).await?;
            hub.tool_server_refused(request, &project).await
        };
        self.answer(cx, chat, run, None, work).await
    }

    async fn ask_for_tool_access(
        &self,
        cx: Context,
        chat: ChatId,
        run: RunId,
        request: AskForToolAccess,
    ) -> HandlerResult<Result<ToolAccess, ApiError>> {
        let work = |hub: Arc<Hub>, chat: super::ChatKey, _| async move {
            hub.project_with(&chat.workspace_id, &request.server).await?;
            hub.tool_server_wants_access(request).await
        };
        self.answer(cx, chat, run, None, work).await
    }

    async fn renew_agent_login(
        &self,
        cx: Context,
        chat: ChatId,
        request: RenewAgentLogin,
    ) -> HandlerResult<Result<RenewedLogin, ApiError>> {
        let run = request.run;
        let work = |hub: Arc<Hub>, chat, _| async move { hub.renew_agent_login(chat, request).await };
        self.answer(cx, chat, run, None, work).await
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::ErrorCode;
    use protocol::client::switches::Switch;
    use protocol::event::EventBody;
    use protocol::fixtures::mcp::{body, said};
    use protocol::model::ChatId;
    use protocol::prompt::Prompt;
    use protocol::worker::ForwardMcp;
    use protocol::worker::agent_calls::AgentCallsClient;
    use protocol::worker::computer::{ComputerClient, Permission};
    use serde_json::json;

    use crate::hub::stand_in_workers::{a_chat, hub_with_stand_in_workers, sends, the_agent_says};

    fn list_tools() -> ForwardMcp {
        let body = String::from_utf8(body("tools/list", &json!({}))).unwrap();
        ForwardMcp { turn: None, question_run: None, key: "k".into(), headers: said(), body }
    }

    #[tokio::test]
    async fn a_worker_is_answered_only_for_the_run_a_chat_in_its_workspace_is_on() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (workspace, chat) = a_chat(&hub).await;
        let (_, elsewhere) = a_chat(&hub).await;
        for chat in [&elsewhere.id, &chat.id] {
            let prompt = sends(&hub, chat, Prompt::new("work")).await;
            the_agent_says(&hub, &asked, chat, [EventBody::PromptTaken { prompt }]).await;
        }
        let run = |chat: &ChatId| asked.launches(chat).pop().unwrap().run;
        let worker = asked.worker(&workspace.id).hub().unwrap();
        let (calls, computer) = (AgentCallsClient::new(worker.clone()), ComputerClient::new(worker));
        let (live, older) = (run(&chat.id), run(&elsewhere.id));

        let answered = calls.forward_mcp(chat.id.clone(), live, list_tools()).await.unwrap().unwrap();
        assert_eq!(answered.status, 200);
        for on in [true, false] {
            hub.set_test_switch(Switch::Computer, on).await;
            let allowed = computer.allowed(chat.id.clone(), live).await.unwrap();
            assert_eq!(allowed, if on { Permission::Allowed } else { Permission::Disabled });
        }

        hub.set_test_switch(Switch::Computer, true).await;
        for (chat, run) in [(chat.id, older), (elsewhere.id, older)] {
            let refused = calls.forward_mcp(chat.clone(), run, list_tools()).await.unwrap().unwrap_err();
            assert_eq!(refused.code, ErrorCode::Unavailable);
            assert_eq!(computer.allowed(chat, run).await.unwrap(), Permission::ChatUnavailable);
        }
    }
}
