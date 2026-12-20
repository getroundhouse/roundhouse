//! The hub knows which workspace a worker is for, so an ask reaches that workspace, and the tool servers every worker
//! has, and nothing else.

mod browser;
mod comments;
mod login;
pub use login::{RenewAgentLogin, RenewedLogin};
pub mod computer;
mod follows;
mod pr_watch;
mod projects;
mod proposals;
mod pull_requests;
mod tool_servers;
mod workspaces;
mod worktrees;

pub use browser::{
    BrowserAnswer, BrowserElement, BrowserTabId, BrowserTool, BrowserToolName, FormField, PageImage, PageImageBytes,
    ScrollDirection, UseBrowser,
};
pub use comments::{DiffComments, ReadDiffComments};
pub use computer::{ComputerAllowed, UseComputer};
pub use follows::{FollowAnswer, StartFollow, StopFollow};
pub use projects::{ImageSetup, ProjectRead, ReadProject, RepositoryRead};
pub use proposals::{ProposalRecord, Propose, ReadProposal, Revise, Withdraw};
pub use pull_requests::{CancelWait, PullRequestAnswer, ReadPullRequest, ReadWait, WaitAnswer};
pub use tool_servers::{AskForToolAccess, RenewToolServer, ToolAccess};
pub use workspaces::{StartWorkspace, WorkspaceStarted};
pub use worktrees::{
    CreateWorktree, ListWorktrees, ListedChild, NewWorktreeOn, OwnWorktree, RemoveWorktree, WorktreeCreated,
    WorktreeRemoval, WorktreeRemoved, Worktrees, WouldLose,
};

mod messages;
pub use messages::{
    Answer, AnswerWith, Ask, AskAnswer, AskId, AskOutcome, AskReply, IncomingAsk, RecentHistory, RecoverHistory,
    ToWorker, WorkerAsk,
};
pub use pr_watch::{PullRequestWaitUntil, ReadPullRequests, StartPullRequestWait};
