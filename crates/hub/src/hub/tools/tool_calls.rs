use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::model::{Session, SessionId, WorkspaceId};
use protocol::worker::{
    AskReply, CancelWait, CreateWorktree, DiffComments, PullRequestAnswer, ReadWait, RemoveWorktree, ServeTools,
    ToolsServing, ToolsToken, UseBrowser, UseComputer, WorkerAsk,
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

    /// The session has to be one of `workspace_id`'s. Answered through `link`, so answering never starts a worker.
    pub(crate) async fn answer_ask(
        self: &Arc<Self>,
        workspace_id: &WorkspaceId,
        link: &WorkerLink,
        session_id: SessionId,
        ask: WorkerAsk,
    ) -> Result<AskReply, ApiError> {
        let session = self.session_for_ask(workspace_id, session_id.clone()).await?;
        match ask {
            WorkerAsk::PullRequest => {
                let pull_request = self.pull_request_for_agent(workspace_id).await?;
                Ok(AskReply::PullRequest(PullRequestAnswer { pull_request }))
            }
            WorkerAsk::PullRequests(asked) => {
                self.remote_for_agent(workspace_id, asked).await.map(AskReply::PullRequests)
            }
            WorkerAsk::StartPullRequestWait(asked) => {
                self.start_remote_wait(workspace_id, session_id, asked).await.map(AskReply::Wait)
            }
            WorkerAsk::Wait(ReadWait { wait }) => self.wait_of(&session_id, wait).await.map(AskReply::Wait),
            WorkerAsk::CancelWait(CancelWait { wait }) => self.cancel_wait(&session_id, wait).await.map(AskReply::Wait),
            WorkerAsk::StartFollow(asked) => {
                self.start_queue_follow(workspace_id, session_id, asked).await.map(AskReply::Follow)
            }
            WorkerAsk::StopFollow(asked) => self.stop_follow(&session_id, asked).await.map(AskReply::Follow),
            WorkerAsk::CreateWorktree(CreateWorktree { on, key }) => {
                self.create_child(workspace_id, link, session_id, on, key).await.map(AskReply::WorktreeCreated)
            }
            WorkerAsk::RemoveWorktree(RemoveWorktree { path, force }) => {
                self.remove_child(workspace_id, link, path, force).await.map(AskReply::from)
            }
            WorkerAsk::ListWorktrees => self.list_worktrees(workspace_id, link).await.map(AskReply::Worktrees),
            WorkerAsk::Propose(asked) => self.propose(workspace_id, session_id, asked).await.map(AskReply::Proposal),
            WorkerAsk::Revise(asked) => self.revise(&session_id, asked).await.map(AskReply::Proposal),
            WorkerAsk::Withdraw(asked) => self.withdraw(&session_id, asked).await.map(AskReply::Proposal),
            WorkerAsk::ReadProposal(asked) => {
                self.read_proposal_revision(&session_id, asked).await.map(AskReply::Proposal)
            }
            WorkerAsk::ReadProject => self.project_for_agent(workspace_id).await.map(AskReply::ProjectRead),
            WorkerAsk::DiffComments => {
                let comments = self.comment_list(workspace_id.clone()).await?;
                Ok(AskReply::DiffComments(DiffComments { comments }))
            }
            WorkerAsk::RenewAgentLogin(asked) => self.renew_agent_login(session, asked).await.map(AskReply::AgentLogin),
            WorkerAsk::RenewToolServer(asked) => {
                let project = self.project_with(workspace_id, &asked.server).await?;
                self.tool_server_refused(asked, &project).await.map(AskReply::ToolServer)
            }
            WorkerAsk::AskForToolAccess(asked) => {
                self.project_with(workspace_id, &asked.server).await?;
                self.tool_server_wants_access(asked).await.map(AskReply::ToolAccess)
            }
            WorkerAsk::Browser(UseBrowser { tool, key }) => match BrowserCall::of(tool) {
                Ok(call) => Ok(AskReply::Browser(self.browser.use_tool(workspace_id, &session_id, call, key).await)),
                Err(NotACall::Answered(answer)) => Ok(AskReply::Browser(answer)),
                Err(NotACall::Unknown) => Err(self.unsupported(None)),
            },
            WorkerAsk::Computer(UseComputer {}) => self.computer_allowed().map(AskReply::Computer),
            WorkerAsk::StartWorkspace(asked) => {
                self.start_workspace(workspace_id, session_id, asked).await.map(AskReply::WorkspaceStarted)
            }
            WorkerAsk::Unknown => Err(self.unsupported(None)),
        }
    }
}

fn unserved(why: &str) -> ApiError {
    ApiError::new(ErrorCode::Worker, format!("the worker didn't serve Roundhouse's tools: {why}"))
}
