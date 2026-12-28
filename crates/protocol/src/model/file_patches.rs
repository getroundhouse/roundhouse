use serde::{Deserialize, Serialize};

use crate::model::FileVersion;

/// Says whether a worktree's file still holds the text an app read, so a client and a worker of different builds have
/// to make it the same way: the SHA-1 of the text's UTF-8, in lowercase hex. It finds a change, not an attacker, since
/// whatever can write the file needn't forge a hash. One that isn't a hash this way matches no text.
#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct TextHash(String);

impl TextHash {
    pub fn of(text: &str) -> Self {
        Self(sha1_smol::Sha1::from(text).digest().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What became of a patch sent to a worktree's file.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum FilePatched {
    /// The file held the text the patch was made from, so it now holds the text the patch was made to. Also what a
    /// patch sent again gives, once the first made the file that.
    #[n(1)]
    Applied {
        /// The version a summary of the worktree's changes gives that text, so the summary after the save costs its
        /// client no read. `None` from a worker from before the field, and for a file reached through a link, whose
        /// version is the link's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        version: Option<FileVersion>,
    },
    /// The file had changed since that text was read, and every hunk of the patch was found once, as it was made from
    /// it, and applied there. The file holds both changes, but where the other was to a hunk's own lines, which can
    /// make them fit a place nearby.
    #[n(2)]
    AppliedOverChanges,
    /// A hunk wasn't found, was found in more than one place, or was found as the patch leaves it, or the file was
    /// being written as it was read, so nothing was written.
    #[n(3)]
    NotApplied,
    /// One a newer worker gives, which says nothing of whether the file changed.
    #[serde(other)]
    #[n(4)]
    Unknown,
}
