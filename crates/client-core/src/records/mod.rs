//! No IO. Lists, feed notices and replies can arrive in any order, and each record keeps whichever copy has the newer
//! revision, so the result is the same however they interleave.

#[cfg(test)]
use protocol::client::HubNotice;
#[cfg(test)]
use protocol::model::{RecordKey, Records, Rev};

mod by_revision;
#[cfg(test)]
mod laws;
mod of_chat;
mod snapshot;
mod workspaces;

pub use of_chat::subagent_named;
pub use snapshot::{
    AccountIdentity, Changes, GithubName, InWorkspace, ListOfModels, Snapshot, Tie, WorkerBuild, WorkspacePullRequest,
};
pub(crate) use workspaces::WorkspaceErrors;

mod cache;
pub use cache::HubRecords;
use cache::{Kept, Taken};
