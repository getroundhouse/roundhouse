//! A file each, outside the database so copying it before a migration stays quick. Each ID is checked as it's turned
//! into a path, so nothing a client or worker sends can name a file anywhere else.

#[cfg(test)]
use protocol::model::{AttachmentId, SessionId};

#[cfg(test)]
mod tests;

mod storage;

pub(crate) use storage::AttachmentFiles;
#[cfg_attr(
    not(any(test, feature = "testing")),
    expect(unreachable_pub, reason = "re-exported under the testing feature")
)]
pub use storage::FileFor;
#[cfg(test)]
use storage::NEW_WORKSPACE_DRAFT_DIR;
