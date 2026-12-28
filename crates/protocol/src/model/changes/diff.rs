use serde::{Deserialize, Serialize};

use super::FileVersion;
use crate::model::CommitId;

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FileDiff {
    #[n(1)]
    pub base_commit: CommitId,
    /// `None` where the worktree holds nothing to read, as for a deleted file, and where the file changed while it was
    /// diffed, so the patch may be of neither version.
    #[n(2)]
    pub version: Option<FileVersion>,
    #[n(3)]
    pub body: FileDiffBody,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "diff", rename_all = "snake_case")]
pub enum FileDiffBody {
    /// With three lines of context, from the line the request names up to `next_line`, which is `None` on the last
    /// page. A single line longer than a page is cut to one, and still ends with a newline.
    #[n(1)]
    Patch {
        #[n(1)]
        patch: String,
        #[n(2)]
        next_line: Option<u32>,
    },
    /// git takes it as binary, or it's larger than git reads to compare. A client reads either side whole.
    #[n(2)]
    Binary,
    /// Nothing differs, as when the file was put back, or an untracked one was deleted.
    #[n(3)]
    Unchanged,
    /// One a newer peer sends, which this build shows as a diff it can't draw.
    #[serde(other)]
    #[n(4)]
    Unknown,
}

/// The 4 MB past which the file tab reads a file a page of lines at a time, as `docs/spec/diff.md` says.
pub const MOST_PATCH_PAGE_BYTES: usize = 4 * 1024 * 1024;
