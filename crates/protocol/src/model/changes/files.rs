use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct LineCounts {
    pub added: u64,
    pub removed: u64,
}

impl LineCounts {
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        Self { added: self.added + other.added, removed: self.removed + other.removed }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    /// From the top of the worktree, with `/` between folders, as git names it. Bytes that aren't UTF-8 are replaced,
    /// and `name_not_utf8` says so.
    pub path: String,
    /// Where a renamed file was at the base commit. `None` for any other change.
    pub from: Option<String>,
    pub status: ChangeStatus,
    /// `None` where git counts no lines: for a file it takes as binary, and for one larger than it reads to compare.
    /// The worker counts an untracked file's the same way, and none of a folder or a file it couldn't read.
    pub lines: Option<LineCounts>,
    /// Changes when what the worktree holds at `path` does, but for a file larger than git reads to compare, whose
    /// version changes with its modified time. `None` for a deleted file, a folder, as a submodule is, and a file the
    /// worker couldn't read.
    pub version: Option<FileVersion>,
    /// `path` or `from` had bytes that aren't UTF-8, so a request that names the file finds nothing, and a client says
    /// its changes can't be shown rather than asking for them. A worker from before the field leaves it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub name_not_utf8: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChangeStatus {
    Added,
    Modified,
    Deleted,
    /// Moved from [`ChangedFile::from`], with content git found close enough to call it the same file.
    Renamed,
    /// Changed between a file, a symbolic link and a submodule.
    TypeChanged,
    Untracked,
    /// One a newer peer sends, which this build shows as a change of no kind it knows.
    #[serde(other)]
    Unknown,
}

/// Compared only with another version of the same file. The worker chooses its form, so another build's worker can give
/// the same content another version, which only costs a client one more read.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct FileVersion(String);

impl FileVersion {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for FileVersion {
    fn from(version: String) -> Self {
        Self(version)
    }
}

impl ChangedFile {
    pub fn at(&self) -> ChangedFileAt {
        ChangedFileAt { untracked: self.status == ChangeStatus::Untracked, path: self.path.clone() }
    }

    pub(super) fn order(&self) -> (bool, &str) {
        (self.status == ChangeStatus::Untracked, self.path.as_str())
    }
}

/// The order a summary and its pages list files in: tracked ones by path, then untracked ones by path. The same path
/// can be in both, as a file deleted from the index and left in the worktree is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChangedFileAt {
    pub untracked: bool,
    pub path: String,
}
