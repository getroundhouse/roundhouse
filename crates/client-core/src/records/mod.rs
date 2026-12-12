//! No IO. Lists, feed notices and replies can arrive in any order, and each record keeps whichever copy has the newer
//! revision, so the result is the same however they interleave.

#[cfg(test)]
use protocol::client::HubNotice;
#[cfg(test)]
use protocol::model::{RecordKey, Records, Rev};

mod by_revision;
#[cfg(test)]
mod laws;
mod of_session;
mod snapshot;

pub use of_session::subagent_named;
pub use snapshot::{
    AccountIdentity, Changes, GithubName, InWorkspace, ListOfModels, Snapshot, Tie, WorkerBuild, WorkspacePullRequest,
};

mod cache;
pub use cache::HubRecords;
use cache::{Kept, Taken};
