//! What the hub changes in a workspace's worktrees. A command that timed out or lost its connection may still be
//! carried out, and each says what sending it again does.

use std::time::Duration;

use super::{AdvanceBase, AttachmentWrite, AttachmentWritten, FilePatch};
use crate::client::ApiError;
use crate::model::FilePatched;

/// Replacing a 6 MB file can send about 12 MB of removed and added lines, taking about 16 s at 6 Mbit/s. Reading and
/// writing the file adds another 12 s at 1 MB/s. A typical save of a few lines can wait behind several other saves.
pub const SAVE_WITHIN: Duration = Duration::from_secs(30);

/// Long enough for the largest attachment at 6 Mbit/s, twice over.
const WRITE_WITHIN: Duration = Duration::from_mins(5);

#[rrpc::service]
pub trait WorktreeWrites {
    /// Repeating the request fails once the branch has advanced.
    #[rpc(timeout = SAVE_WITHIN)]
    fn update_base(request: AdvanceBase) -> Command<Result<(), ApiError>>;

    /// Safe to send again, as [`crate::client::files::WorkspaceFilePatch`] says.
    #[rpc(timeout = SAVE_WITHIN)]
    fn patch(request: FilePatch) -> Command<Result<FilePatched, ApiError>>;

    /// Sent again, it finds the file it wrote.
    #[rpc(timeout = WRITE_WITHIN)]
    fn attach(request: AttachmentWrite) -> Command<Result<AttachmentWritten, ApiError>>;
}
