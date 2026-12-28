use serde::{Deserialize, Serialize};

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct LineCounts {
    #[n(1)]
    pub added: u64,
    #[n(2)]
    pub removed: u64,
}

impl LineCounts {
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        Self { added: self.added + other.added, removed: self.removed + other.removed }
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    /// From the top of the worktree, with `/` between folders, as git names it. Bytes that aren't UTF-8 are replaced,
    /// and `name_not_utf8` says so.
    #[n(1)]
    pub path: String,
    /// Where a renamed file was at the base commit. `None` for any other change.
    #[n(2)]
    pub from: Option<String>,
    #[n(3)]
    pub status: ChangeStatus,
    /// `None` where git counts no lines: for a file it takes as binary, and for one larger than it reads to compare.
    /// The worker counts an untracked file's the same way, and none of a folder or a file it couldn't read.
    #[n(4)]
    pub lines: Option<LineCounts>,
    /// Changes when what the worktree holds at `path` does, but for a file larger than git reads to compare, whose
    /// version changes with its modified time. `None` for a deleted file, a folder, as a submodule is, and a file the
    /// worker couldn't read.
    #[n(5)]
    pub version: Option<FileVersion>,
    /// `path` or `from` had bytes that aren't UTF-8, so a request that names the file finds nothing, and a client says
    /// its changes can't be shown rather than asking for them. A worker from before the field leaves it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(6)]
    pub name_not_utf8: bool,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChangeStatus {
    #[n(1)]
    Added,
    #[n(2)]
    Modified,
    #[n(3)]
    Deleted,
    /// Moved from [`ChangedFile::from`], with content git found close enough to call it the same file.
    #[n(4)]
    Renamed,
    /// Changed between a file, a symbolic link and a submodule.
    #[n(5)]
    TypeChanged,
    #[n(6)]
    Untracked,
    /// One a newer peer sends, which this build shows as a change of no kind it knows.
    #[serde(other)]
    #[n(7)]
    Unknown,
}

/// Compared only with another version of the same file. A worker gives a file it reads whole [`FileVersion::of`] its
/// bytes, and another build's worker can give the same content another version, which only costs a client one more
/// read.
#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct FileVersion(String);

impl FileVersion {
    /// git's ID of `bytes` as a blob, so in a repository of SHA-1 objects it's what `git hash-object --no-filters`
    /// gives the file, and a worker and `test-hub`'s stand-in worker make it the same way.
    pub fn of(bytes: &[u8]) -> Self {
        let mut versioning = Versioning::new(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        versioning.add(bytes);
        versioning.finish()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// [`FileVersion::of`] a file's bytes, given a part at a time, for one too big to hold at once.
pub struct Versioning(sha1_smol::Sha1);

impl Versioning {
    /// `len` is how many bytes are given in all.
    pub fn new(len: u64) -> Self {
        let mut hash = sha1_smol::Sha1::new();
        hash.update(format!("blob {len}\0").as_bytes());
        Self(hash)
    }

    pub fn add(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub fn finish(&self) -> FileVersion {
        FileVersion(self.0.digest().to_string())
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

    /// Tied decoded names can span both a worker's page of changes and an agent's page of names.
    pub fn position_after(&self, previous: Option<&(ChangedFileAt, usize)>) -> (ChangedFileAt, usize) {
        let at = self.at();
        let prior = previous.filter(|(last, _)| *last == at).map_or(0, |(_, n)| *n);
        (at, prior.saturating_add(1))
    }

    pub(super) fn order(&self) -> (bool, &str) {
        (self.status == ChangeStatus::Untracked, self.path.as_str())
    }
}

/// The order a summary and its pages list files in: tracked ones by path, then untracked ones by path. The same path
/// can be in both, as a file deleted from the index and left in the worktree is.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChangedFileAt {
    #[n(1)]
    pub untracked: bool,
    #[n(2)]
    pub path: String,
}
