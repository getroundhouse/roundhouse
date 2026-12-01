#[cfg(test)]
use protocol::model::{Branches, Head, Upstream, WorkspaceId};
#[cfg(test)]
use protocol::worker::WorkerFrame;

#[cfg(test)]
mod tests;

mod branch_records;

#[cfg(test)]
use branch_records::{Moved, moved};
