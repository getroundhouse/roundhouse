use serde::{Deserialize, Serialize};

use super::FileVersion;
use crate::model::CommitId;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FileDiff {
    pub base_commit: CommitId,
    /// `None` where the worktree holds nothing to read, as for a deleted file, and where the file changed while it was
    /// diffed, so the patch may be of neither version.
    pub version: Option<FileVersion>,
    pub body: FileDiffBody,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "diff", rename_all = "snake_case")]
pub enum FileDiffBody {
    /// With three lines of context, from the line the request names up to `next_line`, which is `None` on the last
    /// page. A single line longer than a page is cut to one, and still ends with a newline.
    Patch { patch: String, next_line: Option<u32> },
    /// git takes it as binary, or it's larger than git reads to compare. A client reads either side whole.
    Binary,
    /// Nothing differs, as when the file was put back, or an untracked one was deleted.
    Unchanged,
    /// One a newer peer sends, which this build shows as a diff it can't draw.
    #[serde(other)]
    Unknown,
}

/// The most of one file's diff the worker sends in a page, so a file tab reads a bigger diff a page at a time.
pub const MOST_PATCH_PAGE_BYTES: usize = 4 * 1024 * 1024;
