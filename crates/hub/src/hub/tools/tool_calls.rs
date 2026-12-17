use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::model::{Session, SessionId, WorkspaceId};
use protocol::worker::{
    AskReply, CancelWait, CreateWorktree, DiffComments, IncomingAsk as R, PullRequestAnswer, ReadWait, RemoveWorktree,
    ServeTools, ToolsServing, ToolsToken, UseBrowser, UseComputer, WorkerAsk,
};

use super::super::{Hub, new_id};
use crate::browser_sessions::{BrowserCall, NotACall};
use crate::worker_link::WorkerLink;

/// A worker on this machine starts serving in milliseconds, so one slow to serve fails the launch, and the next launch
/// asks it again.
const SERVE_TIMEOUT: Duration = Duration::from_secs(10);

impl Hub {
    /// Has the worker serve the tools on the port they were last on, unless something else has taken it, and answers
    /// with the session's first token for them. An agent never starts without them, so a worker that doesn't serve them
    /// fails the launch.
    pub(crate) async fn tools_for(
        &self,
        workspace_id: &WorkspaceId,
        session_id: &SessionId,
        link: &WorkerLink,
    ) -> Result<ToolsToken, ApiError> {
        let id = workspace_id.clone();
        let recorded = self.blocking(move |store| store.tools_port(&id)).await?;
        let serving = link.call(ServeTools { port: recorded });
        let ToolsServing { port } = match tokio::time::timeout(SERVE_TIMEOUT, serving).await {
            Ok(served) => served.map_err(|e| unserved(&error_chain(&e)))?,
            Err(_) => return Err(unserved(&format!("it didn't answer within {SERVE_TIMEOUT:?}"))),
        };
        if recorded != Some(port) {
            let id = workspace_id.clone();
            self.blocking(move |store| store.set_tools_port(&id, port)).await?;
        }
        let (id, made) = (session_id.clone(), ToolsToken::new(new_id()));
        self.blocking(move |store| store.tools_token(&id, &made)).await
    }

    async fn session_for_ask(&self, workspace_id: &WorkspaceId, id: SessionId) -> Result<Session, ApiError> {
        let session = self.session_get(id).await?;
        if session.workspace_id != *workspace_id {
            return Err(ApiError::new(ErrorCode::NotFound, "that chat isn't in this workspace"));
        }
        Ok(session)
    }

    /// The session has to be one of `workspace_id`'s. A diff may start the target workspace's worker.
    #[cfg(test)]
    pub(crate) async fn answer_ask(
        self: &Arc<Self>,
        workspace_id: &WorkspaceId,
        link: &WorkerLink,
        session_id: SessionId,
        ask: WorkerAsk,
    ) -> Result<AskReply, ApiError> {
        self.answer_invocation(workspace_id, link, session_id, ask, None).await
    }

    pub(crate) async fn answer_invocation(
        self: &Arc<Self>,
        workspace_id: &WorkspaceId,
        link: &WorkerLink,
        session_id: SessionId,
        ask: WorkerAsk,
        operation_id: Option<protocol::model::RpcId>,
    ) -> Result<AskReply, ApiError> {
        let session = self.session_for_ask(workspace_id, session_id.clone()).await?;
        let attempt = self.worker_attempts.enter_ask(&session_id, &ask, operation_id.as_ref())?;
        let Some(attempt) = attempt else { return self.perform_ask(workspace_id, link, session, ask).await };
        self.run_attempt(attempt, operation_id.is_some(), || self.perform_ask(workspace_id, link, session, ask)).await
    }

    pub(super) async fn run_attempt<F: Future<Output = Result<AskReply, ApiError>>>(
        &self,
        attempt: crate::retries::Attempt<'_, AskReply>,
        durable: bool,
        work: impl FnOnce() -> F,
    ) -> Result<AskReply, ApiError> {
        let operation = attempt.operation().filter(|_| durable);
        attempt
            .run(async || {
                let Some(operation) = operation else { return work().await };
                if let Some(saved) = self.recorded(operation).await? {
                    return self.replay_ask(saved).await;
                }
                operation.run(work()).await
            })
            .await
    }

    async fn replay_ask(&self, saved: crate::store::operations::Saved) -> Result<AskReply, ApiError> {
        use crate::store::operations::Saved;
        match saved {
            Saved::Follow(id) => Ok(AskReply::Follow(self.replay_follow(id).await?)),
            Saved::Proposal(id) => {
                let proposal = self.blocking(move |store| store.get_proposal(&id)).await?;
                Ok(AskReply::Proposal(protocol::worker::ProposalRecord { proposal, revision: None }))
            }
            Saved::Question(_)
            | Saved::Comment(_)
            | Saved::Unconfirmed(_)
            | Saved::ArchiveAfterTurn(_)
            | Saved::NeedsForce(_)
            | Saved::Deleted
            | Saved::Project(_)
            | Saved::Rename(_)
            | Saved::Switch(_)
            | Saved::Added(_)
            | Saved::Prepared(_)
            | Saved::Workspace(_)
            | Saved::Session(_)
            | Saved::Title(_)
            | Saved::Draft
            | Saved::Sent(_)
            | Saved::FollowedChat(..)
            | Saved::FollowedMessage(..)
            | Saved::Message(_)
            | Saved::Queued(_) => Err(crate::error::internal("a client operation on the worker link")),
        }
    }

    async fn history_for(
        &self,
        id: &SessionId,
        link: &WorkerLink,
        ask: protocol::worker::RecoverHistory,
    ) -> Result<protocol::worker::RecentHistory, ApiError> {
        let live = self.sessions.lock().live.get(id).cloned();
        let live = live.ok_or_else(|| ApiError::new(ErrorCode::Conflict, "this chat has no running agent"))?;
        live.recover_history(self, link.id, ask.run).await
    }

    async fn perform_ask(
        self: &Arc<Self>,
        workspace_id: &WorkspaceId,
        link: &WorkerLink,
        session: Session,
        ask: WorkerAsk,
    ) -> Result<AskReply, ApiError> {
        let session_id = session.id.clone();
        match ask.dispatch::<AskReply>() {
            R::CreateWorktree(CreateWorktree { on, key }, reply) => {
                self.create_child(workspace_id, link, session_id, on, key).await.map(reply)
            }
            R::RemoveWorktree(RemoveWorktree { path, force }, reply) => {
                self.remove_child(workspace_id, link, path, force).await.map(reply)
            }
            R::ListWorktrees(reply) => self.list_worktrees(workspace_id, link).await.map(reply),
            R::RenewAgentLogin(asked, reply) => self.renew_agent_login(session, asked).await.map(reply),
            R::RecoverHistory(ask, reply) => self.history_for(&session_id, link, ask).await.map(reply),
            R::ForwardMcp(request, reply) => {
                // A tool can start a workspace. Keep its future off the stack of every other worker ask.
                Ok(reply(Box::pin(super::mcp::answer(self, link, &session, request)).await))
            }
            // Goes at worker protocol 8: workers on 6 can still dispatch individual tools.
            R::PullRequest(reply) => {
                let pull_request = self.pull_request_for_agent(workspace_id).await?;
                Ok(reply(PullRequestAnswer { pull_request }))
            }
            R::PullRequests(asked, reply) => self.remote_for_agent(workspace_id, asked).await.map(reply),
            R::StartPullRequestWait(asked, reply) => {
                self.start_remote_wait(workspace_id, session_id, asked).await.map(reply)
            }
            R::Wait(ReadWait { wait }, reply) => self.wait_of(&session_id, wait).await.map(reply),
            R::CancelWait(CancelWait { wait }, reply) => self.cancel_wait(&session_id, wait).await.map(reply),
            R::StartFollow(asked, reply) => self.start_queue_follow(workspace_id, session_id, asked).await.map(reply),
            R::StopFollow(asked, reply) => self.stop_follow(&session_id, asked).await.map(reply),
            R::Propose(asked, reply) => self.propose(workspace_id, session_id, asked).await.map(reply),
            R::Revise(asked, reply) => self.revise(&session_id, asked).await.map(reply),
            R::Withdraw(asked, reply) => self.withdraw(&session_id, asked).await.map(reply),
            R::ReadProposal(asked, reply) => self.read_proposal_revision(asked).await.map(reply),
            R::ListWorkspaces(ask, reply) => self.agent_workspaces(&session, ask).await.map(reply),
            R::ReadWorkspace(ask, reply) => self.agent_workspace(&session, ask).await.map(reply),
            R::ReadChat(ask, reply) => self.agent_chat(ask).await.map(reply),
            R::ReadTranscript(ask, reply) => self.agent_transcript(ask).await.map(reply),
            R::ReadPrompts(ask, reply) => self.agent_prompts(ask).await.map(reply),
            R::ReadWorkspaceDiff(ask, reply) => self.agent_diff(ask).await.map(reply),
            R::ReadProject(reply) => self.project_for_agent(workspace_id).await.map(reply),
            R::StartWorkspace(asked, reply) => self.start_workspace(workspace_id, session_id, asked).await.map(reply),
            R::DiffComments(reply) => {
                let comments = self.comment_list(workspace_id.clone()).await?;
                Ok(reply(DiffComments { comments }))
            }
            R::RenewToolServer(asked, reply) => {
                let project = self.project_with(workspace_id, &asked.server).await?;
                self.tool_server_refused(asked, &project).await.map(reply)
            }
            R::AskForToolAccess(asked, reply) => {
                self.project_with(workspace_id, &asked.server).await?;
                self.tool_server_wants_access(asked).await.map(reply)
            }
            R::Browser(UseBrowser { tool, key }, reply) => match BrowserCall::of(tool) {
                Ok(call) => Ok(reply(self.browser.use_tool(workspace_id, &session_id, call, key).await)),
                Err(NotACall::Answered(answer)) => Ok(reply(answer)),
                Err(NotACall::Unknown) => Err(self.unsupported(None)),
            },
            R::Computer(UseComputer {}, reply) => self.computer_allowed().map(reply),
            R::Unknown => Err(self.unsupported(None)),
        }
    }
}

fn unserved(why: &str) -> ApiError {
    ApiError::new(ErrorCode::Worker, format!("the worker didn't serve Roundhouse's tools: {why}"))
}
