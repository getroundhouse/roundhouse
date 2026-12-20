use protocol_macros::protocol;
use pull_requests::{CancelWait, PullRequestAnswer, ReadPullRequest, ReadWait, WaitAnswer};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use worktrees::{
    CreateWorktree, RemoveWorktree, WorktreeCreated, WorktreeRemoval, WorktreeRemoved, Worktrees, WouldLose,
};

use super::super::{ProxiedServer, WorkerRequest};
use super::{
    AskForToolAccess, BrowserAnswer, ComputerAllowed, DiffComments, FollowAnswer, ProjectRead, ProposalRecord, Propose,
    ReadProposal, ReadPullRequests, RenewToolServer, Revise, StartFollow, StartPullRequestWait, StartWorkspace,
    StopFollow, ToolAccess, UseBrowser, UseComputer, Withdraw, WorkspaceStarted, pull_requests, worktrees,
};
use crate::client::Outcome;
use crate::frame;
use crate::frame::Call;
use crate::worker::reads::{
    ChatRead, ListWorkspaces, ReadChat, ReadPrompts, ReadTranscript, ReadWorkspace, ReadWorkspaceDiff, TranscriptRead,
    WorkspaceDiffRead, WorkspaceRead, WorkspacesListed,
};

/// Numbered by the worker, apart from the hub's calls.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct AskId(pub(super) u64);

impl AskId {
    pub fn new(id: u64) -> Self {
        Self(id)
    }

    /// Reads an ask's ID from a frame that didn't decode, as one from a newer worker after a rollback, so the hub can
    /// still refuse it rather than leave the agent's call waiting. Of the frames that name an `id`, only an ask says
    /// `"frame":"ask"`.
    pub fn of_unreadable(line: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        struct Ask {
            frame: String,
            id: Option<AskId>,
        }
        frame::decode::<Ask>(line).ok().filter(|ask| ask.frame == "ask").and_then(|ask| ask.id)
    }
}

/// A call's request is unread when this build can't read it, for the worker to refuse, as [`frame::read_call`] says.
#[derive(Debug)]
#[expect(clippy::large_enum_variant, reason = "a line is taken apart as it's read, so its size costs nothing")]
pub enum ToWorker {
    Call(Call<WorkerRequest>),
    Answer(AskAnswer),
}

/// Tells an answer from a call that didn't read, by the field only an answer has.
#[derive(Deserialize)]
struct Answering {
    pub(super) answer: Option<IgnoredAny>,
}

impl ToWorker {
    /// Reads a call as a call, once, and only a line that names no call as an answer. An untagged enum would read
    /// every line twice, which for a call carrying a file costs the file again.
    pub fn decode(line: &[u8]) -> serde_json::Result<Self> {
        let not_a_call = match frame::read_call(line) {
            Ok(call) => return Ok(Self::Call(call)),
            Err(e) => e,
        };
        match frame::decode::<Answering>(line) {
            Ok(Answering { answer: Some(_) }) => frame::decode::<AskAnswer>(line).map(Self::Answer),
            Ok(Answering { answer: None }) | Err(_) => Err(not_a_call),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AskAnswer {
    pub answer: AskId,
    #[serde(flatten)]
    pub outcome: AskOutcome,
}

pub type AskOutcome = Outcome<AskReply>;

pub trait Ask {
    type Answer: Answer;

    fn into_ask(self) -> WorkerAsk;
}

pub trait Answer: Sized + serde::Serialize + serde::de::DeserializeOwned + Send + 'static {
    fn tagged(self) -> AskReply;

    #[expect(
        clippy::result_large_err,
        reason = "an answer is moved once, as it's read, so boxing one of another kind would only add an allocation"
    )]
    fn read(reply: AskReply) -> Result<Self, AskReply>;
}

/// Asked only after the CLI says the conversation it was to resume is missing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RecoverHistory {
    pub run: crate::model::RunId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RecentHistory {
    pub items: Vec<crate::capability::conversation::HistoryItem>,
}

#[protocol(asks)]
pub trait Worker {
    #[call(stream = control, retry = keyed(key))]
    fn forward_mcp(request: crate::worker::ForwardMcp) -> crate::mcp::Response;

    #[call(stream = control, retry = safe)]
    fn renew_agent_login(request: super::RenewAgentLogin) -> crate::model::AgentLogin;
    #[call(stream = control, retry = safe)]
    fn recover_history(request: RecoverHistory) -> RecentHistory;
    #[call(stream = control, retry = keyed(key))]
    fn create_worktree(request: CreateWorktree) -> WorktreeCreated;
    #[call(stream = control, retry = never)]
    fn remove_worktree(request: RemoveWorktree) -> WorktreeRemoval;
    #[call(stream = control, retry = safe, unit)]
    fn list_worktrees(request: super::ListWorktrees) -> Worktrees;

    // Goes at worker protocol 8: workers on 6 that serve `roundhouse` themselves send these per-tool asks.
    #[call(stream = control, retry = safe)]
    fn read_workspace_diff(request: ReadWorkspaceDiff) -> WorkspaceDiffRead;
    #[call(stream = control, retry = safe)]
    fn read_transcript(request: ReadTranscript) -> TranscriptRead;
    #[call(stream = control, retry = safe)]
    fn read_prompts(request: ReadPrompts) -> TranscriptRead;
    #[call(stream = control, retry = safe)]
    fn read_chat(request: ReadChat) -> ChatRead;
    #[call(stream = control, retry = safe)]
    fn read_workspace(request: ReadWorkspace) -> WorkspaceRead;
    #[call(stream = control, retry = safe)]
    fn list_workspaces(request: ListWorkspaces) -> WorkspacesListed;
    #[call(stream = control, retry = safe, unit)]
    fn read_project(request: super::ReadProject) -> ProjectRead;
    #[call(stream = control, retry = keyed(key))]
    fn start_workspace(request: StartWorkspace) -> WorkspaceStarted;
    #[call(stream = control, retry = safe, unit)]
    fn pull_request(request: ReadPullRequest) -> PullRequestAnswer;
    #[call(stream = control, retry = safe)]
    fn pull_requests(request: ReadPullRequests) -> crate::model::PullRequestsSnapshot;
    #[call(stream = control, retry = never)]
    fn start_pull_request_wait(request: StartPullRequestWait) -> WaitAnswer;
    #[call(stream = control, retry = safe)]
    fn wait(request: ReadWait) -> WaitAnswer;
    #[call(stream = control, retry = safe)]
    fn cancel_wait(request: CancelWait) -> WaitAnswer;
    #[call(stream = control, retry = durable(key))]
    fn start_follow(request: StartFollow) -> FollowAnswer;
    #[call(stream = control, retry = safe)]
    fn stop_follow(request: StopFollow) -> FollowAnswer;
    #[call(stream = control, retry = safe, unit)]
    fn diff_comments(request: super::ReadDiffComments) -> DiffComments;
    #[call(stream = control, retry = durable(key))]
    fn propose(request: Propose) -> ProposalRecord;
    #[call(stream = control, retry = durable(key))]
    fn revise(request: Revise) -> ProposalRecord;
    #[call(stream = control, retry = safe)]
    fn withdraw(request: Withdraw) -> ProposalRecord;
    #[call(stream = control, retry = safe)]
    fn read_proposal(request: ReadProposal) -> ProposalRecord;

    #[call(stream = control, retry = safe)]
    fn renew_tool_server(request: RenewToolServer) -> ProxiedServer;
    #[call(stream = control, retry = safe)]
    fn ask_for_tool_access(request: AskForToolAccess) -> ToolAccess;
    #[call(stream = control, retry = by_request)]
    fn browser(request: UseBrowser) -> BrowserAnswer;
    #[call(stream = control, retry = safe)]
    fn computer(request: UseComputer) -> ComputerAllowed;
}

crate::rpc::shared_responses! {
    AskReply, Answer;
    Mcp(crate::mcp::Response),
    PullRequest(PullRequestAnswer),
    PullRequests(crate::model::PullRequestsSnapshot),
    Wait(WaitAnswer),
    Follow(FollowAnswer),
    WorktreeCreated(WorktreeCreated),
    WorktreeRemoved[WorktreeRemoved],
    WouldLose[WouldLose],
    Worktrees(Worktrees),
    DiffComments(DiffComments),
    Proposal(ProposalRecord),
    WorkspacesListed(WorkspacesListed),
    WorkspaceRead(WorkspaceRead),
    ChatRead(ChatRead),
    TranscriptRead(TranscriptRead),
    WorkspaceDiffRead(WorkspaceDiffRead),
    ProjectRead(ProjectRead),
    AgentLogin(crate::model::AgentLogin),
    RecentHistory(RecentHistory),
    ToolServer(ProxiedServer),
    ToolAccess(ToolAccess),
    Browser(BrowserAnswer),
    Computer(ComputerAllowed),
    WorkspaceStarted(WorkspaceStarted),
}

impl AskReply {
    /// The reply's kind, without what's in it, which can be what someone wrote.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            AskReply::Mcp(_) => "mcp",
            AskReply::PullRequest(_) => "pull_request",
            AskReply::PullRequests(_) => "pull_requests",
            AskReply::Wait(_) => "wait",
            AskReply::Follow(_) => "follow",
            AskReply::WorktreeCreated(_) => "worktree_created",
            AskReply::WorktreeRemoved(_) => "worktree_removed",
            AskReply::WouldLose(_) => "would_lose",
            AskReply::Worktrees(_) => "worktrees",
            AskReply::DiffComments(_) => "diff_comments",
            AskReply::Proposal(_) => "proposal",
            AskReply::WorkspacesListed(_) => "workspaces_listed",
            AskReply::WorkspaceRead(_) => "workspace_read",
            AskReply::ChatRead(_) => "chat_read",
            AskReply::TranscriptRead(_) => "transcript_read",
            AskReply::WorkspaceDiffRead(_) => "workspace_diff_read",
            AskReply::ProjectRead(_) => "project_read",
            AskReply::AgentLogin(_) => "agent_login",
            AskReply::RecentHistory(_) => "recent_history",
            AskReply::ToolServer(_) => "tool_server",
            AskReply::ToolAccess(_) => "tool_access",
            AskReply::Browser(_) => "browser",
            AskReply::Computer(_) => "computer",
            AskReply::WorkspaceStarted(_) => "workspace_started",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ErrorCode;
    use crate::fixtures;
    use crate::model::GitStatus;

    #[test]
    fn a_call_reads_as_a_call_and_an_answer_as_an_answer() {
        let call = br#"{"id":4,"request":{"method":"git_status","path":"/w"}}"#;
        let answer = br#"{"answer":4,"response":{"result":"pull_request","pull_request":null}}"#;
        let refused = br#"{"answer":5,"error":{"code":"unsupported","message":"no"}}"#;

        let ToWorker::Call(Call { id: 4, request: Ok(WorkerRequest::GitStatus(status)) }) =
            ToWorker::decode(call).unwrap()
        else {
            panic!("a call reads as a call");
        };
        assert_eq!(status.path, "/w");
        let ToWorker::Answer(answered) = ToWorker::decode(answer).unwrap() else {
            panic!("an answer reads as an answer");
        };
        assert_eq!(
            answered,
            AskAnswer {
                answer: AskId::new(4),
                outcome: Outcome::Response(AskReply::PullRequest(PullRequestAnswer { pull_request: None }))
            }
        );
        let ToWorker::Answer(AskAnswer { outcome: Outcome::Error(error), .. }) = ToWorker::decode(refused).unwrap()
        else {
            panic!("a refusal is an answer");
        };
        assert_eq!(error.code, ErrorCode::Unsupported);
    }

    #[test]
    fn a_call_this_build_cant_read_is_still_a_call_and_an_answer_it_cant_read_is_neither() {
        let ToWorker::Call(Call { id: 4, request: Err(call) }) =
            ToWorker::decode(br#"{"id":4,"request":{"method":"git_status"}}"#).unwrap()
        else {
            panic!("a call this build can't read is still a call, for the worker to refuse");
        };
        let answer = ToWorker::decode(br#"{"answer":4,"response":{"result":"nonsense"}}"#).unwrap_err();
        let neither = ToWorker::decode(br#"{"something":4}"#).unwrap_err();

        assert!(call.to_string().contains("path"), "says what the call lacked: {call}");
        assert!(answer.to_string().contains("nonsense"), "says what was wrong with the answer: {answer}");
        assert!(neither.to_string().contains("id"), "says what a call would have had: {neither}");
    }

    #[test]
    fn an_ask_that_doesnt_read_still_names_itself_and_nothing_else_does() {
        let ask = br#"{"frame":"ask","id":9,"session_id":{"newer":true},"ask":{"method":"pull_request"}}"#;
        let reply = br#"{"frame":"reply","id":9,"response":{"result":"newer"}}"#;

        assert_eq!(AskId::of_unreadable(ask), Some(AskId::new(9)));
        assert_eq!(AskId::of_unreadable(reply), None);
        assert_eq!(AskId::of_unreadable(b"not json"), None);
    }

    #[test]
    fn an_ask_with_no_fields_is_sent_as_its_own_method() {
        assert_eq!(serde_json::to_string(&ReadPullRequest.into_ask()).unwrap(), r#"{"method":"pull_request"}"#);
    }

    #[test]
    fn an_answer_reads_as_what_its_ask_names_and_any_other_is_given_back() {
        let pull_request = AskReply::PullRequest(PullRequestAnswer { pull_request: None });

        assert_eq!(PullRequestAnswer::read(pull_request.clone()), Ok(PullRequestAnswer { pull_request: None }));
        assert_eq!(WaitAnswer::read(pull_request.clone()), Err(pull_request));
    }

    #[test]
    fn a_removal_reads_either_of_its_answers_and_gives_any_other_back() {
        let removed = WorktreeRemoved { worktree: fixtures::child_worktree("c"), last: None };
        let would_lose = WouldLose { status: GitStatus::default() };
        let pull_request = AskReply::PullRequest(PullRequestAnswer { pull_request: None });

        let read = WorktreeRemoval::read;
        assert_eq!(read(AskReply::WorktreeRemoved(removed.clone())), Ok(WorktreeRemoval::Removed(removed)));
        assert_eq!(read(AskReply::WouldLose(would_lose.clone())), Ok(WorktreeRemoval::WouldLose(would_lose.clone())));
        assert_eq!(read(pull_request.clone()), Err(pull_request));
        let sent = AskReply::from(WorktreeRemoval::WouldLose(would_lose.clone()));
        assert_eq!(sent, AskReply::WouldLose(would_lose), "and each goes back as the answer it was read from");
    }

    #[test]
    fn an_ask_from_a_newer_worker_reads_as_unknown() {
        let ask: WorkerAsk = serde_json::from_str(r#"{"method":"something_new","with":1}"#).unwrap();

        assert_eq!(ask, WorkerAsk::Unknown);
    }
}
