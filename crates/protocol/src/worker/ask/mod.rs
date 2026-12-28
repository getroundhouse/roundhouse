//! The hub knows which workspace a worker is for, so an ask reaches that workspace, and the tool servers every worker
//! has, and nothing else.

mod browser;
mod login;
pub use login::{RenewAgentLogin, RenewedLogin};
pub mod computer;
mod follows;
mod pr_watch;
mod projects;
mod proposals;
mod pull_requests;
mod tool_servers;

pub use browser::{
    BrowserAnswer, BrowserElement, BrowserTabId, BrowserTool, BrowserToolName, FormField, PageImage, PageImageBytes,
    ScrollDirection, UseBrowser,
};
pub use follows::{FollowAnswer, StartFollow, StopFollow};
pub use pr_watch::{PullRequestWaitUntil, ReadPullRequests};
pub use projects::{ImageSetup, ProjectRead, RepositoryRead};
pub use proposals::{ProposalRecord, Propose, ReadProposal, Revise, Withdraw};
pub use pull_requests::WaitAnswer;
pub use tool_servers::{AskForToolAccess, RenewToolServer, ToolAccess};
