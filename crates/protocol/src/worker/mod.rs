//! Workers own no lasting records: the hub assigns sequence numbers and stores events.

mod agents;
mod archived;
mod ask;
mod base_images;
mod children;
pub mod connection;
mod frames;
mod git_credential;
pub mod metrics;
mod one_off;
pub mod preflight;
pub mod previous;
pub mod reads;
mod repo_source;
mod repo_url;
mod terminals;
pub mod tool_proxy;
mod tool_servers;
mod tools;
pub mod v7;
mod workspaces;
mod worktree;

pub use agents::{AgentControl, AgentSpec, AgentStarted, AgentStop, CLI_PREPARATION, Delivery};
pub use archived::{ArchivedBranch, ArchivedBundle, ArchivedGit, CaptureArchive, MAX_ARCHIVED_BUNDLE_BYTES};
pub use ask::{
    Answer, AnswerWith, Ask, AskAnswer, AskForToolAccess, AskId, AskOutcome, AskReply, BrowserAnswer, BrowserElement,
    BrowserTabId, BrowserTool, BrowserToolName, CancelWait, ComputerAllowed, CreateWorktree, DiffComments,
    FollowAnswer, FormField, ImageSetup, IncomingAsk, ListWorktrees, ListedChild, NewWorktreeOn, OwnWorktree,
    PageImage, PageImageBytes, ProjectRead, ProposalRecord, Propose, PullRequestAnswer, PullRequestWaitUntil,
    ReadDiffComments, ReadProject, ReadProposal, ReadPullRequest, ReadPullRequests, ReadWait, RecentHistory,
    RecoverHistory, RemoveWorktree, RenewAgentLogin, RenewToolServer, RenewedLogin, RepositoryRead, Revise,
    ScrollDirection, StartFollow, StartPullRequestWait, StartWorkspace, StopFollow, ToWorker, ToolAccess, UseBrowser,
    UseComputer, WaitAnswer, Withdraw, WorkerAsk, WorkspaceStarted, WorktreeCreated, WorktreeRemoval, WorktreeRemoved,
    Worktrees, WouldLose, computer,
};
pub use base_images::{BaseImagePrepared, PrepareBaseImage, RunImageScript};
pub use children::{AddChildWorktree, ChildBranch, ChildWorktreeAdded, WatchChildBranches};
pub use connection::{Hello, HelloReply, Received, RunningAgent, RunningAgents, RunningAgentsReply, Stop};
pub use frames::WorkerFrame;
pub use git_credential::{GitCredential, GitCredentialSet, GitIdentity, GithubCredential};
pub use one_off::{AccountFor, TitleFor, TitleReply};
pub use repo_source::RepoSource;
pub use repo_url::{
    CloneRepository, InitRepository, InspectRepository, LinkRepository, ReadRepoUrl, RemoveProjectClones, RepoUrlReply,
    RepositoryDetails,
};
pub use terminals::{
    RunningTerminal, RunningTerminals, RunningTerminalsReply, TerminalBounds, TerminalFit, TerminalRows, TerminalStart,
    TerminalStop, TerminalText, TerminalTyped, TerminalWatch,
};
pub use tool_servers::{ProxiedServer, ServerHeader, ServerHeaderValue, ServerSignIn, TokenNumber, ToolServersSet};
pub use tools::{
    ASK_PARENT, ASK_QUESTION, BROWSER_SERVER, COMPUTER_SERVER, ForwardMcp, PROJECT_REVIEW, PROPOSE, REVISE_PROPOSAL,
    ReadToolFiles, ServeTools, TOOL_FILE_TRANSFER, TOOLS_SERVER, ToolFile, ToolFileKind, ToolFiles, ToolsServing,
    ToolsToken, UPDATE_PROJECT, WAIT_TOOL, WAITS_TOOL, WITHDRAW_PROPOSAL, WITHDRAW_QUESTION, is_proposal_tool,
    is_question_tool,
};
pub use workspaces::{
    ArchiveScript, CancelSetup, NamesGitHas, NamesGitHasReply, PrepareWorkspace, RemoveWorkspace, RestoreWorkspace,
    SetupDone, SetupLog, SetupLogReply, SetupWorkspace, WorkspaceReady, WorktreeFolder, WorktreeThere,
    WorktreeThereReply,
};
pub use worktree::{
    AttachmentWrite, AttachmentWritten, DiffFile, FileOpenAt, FilePages, FilePatch, FileRead, FileReadAt,
    FileReadRange, FolderRead, GitDiff, GitStatus, ListChangedFiles, ListChangedFilesAt, ListFiles, SummarizeChanges,
    WatchBranches, WatchChanges,
};

mod messages;
pub use messages::{
    HUB_SPEAKS, Incoming, Reply, Request, Respond, WORKER_PROTOCOL_VERSION, WorkerCall, WorkerOutcome, WorkerRequest,
    WorkerResponse,
};
