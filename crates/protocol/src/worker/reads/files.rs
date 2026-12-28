use serde::{Deserialize, Serialize};

use crate::model::{ChangedFile, ChangedFileAt, CommitId, LineCounts, WorkspaceId};

#[derive(Clone, Debug, PartialEq)]
pub struct ReadWorkspaceDiff {
    pub workspace: WorkspaceId,
    pub paths: Vec<String>,
    pub after: Option<DiffPosition>,
}

impl ReadWorkspaceDiff {
    pub fn valid_position(&self) -> bool {
        match self.after.as_ref().map(|a| &a.position) {
            None => true,
            Some(FilePosition::Listed { occurrence, .. }) => self.paths.is_empty() && *occurrence > 0,
            Some(FilePosition::Selected { paths_read }) => *paths_read > 0 && *paths_read < self.paths.len(),
            Some(FilePosition::Unknown) => false,
        }
    }

    pub fn listed_at(&self) -> Option<(ChangedFileAt, usize)> {
        let FilePosition::Listed { path, untracked, occurrence } = &self.after.as_ref()?.position else { return None };
        Some((ChangedFileAt { path: path.clone(), untracked: *untracked }, *occurrence))
    }

    pub fn paths_read(&self) -> usize {
        if let Some(FilePosition::Selected { paths_read }) = self.after.as_ref().map(|a| &a.position) {
            *paths_read
        } else {
            0
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiffPosition {
    pub base_commit: CommitId,
    pub position: FilePosition,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FilePosition {
    Listed { path: String, untracked: bool, occurrence: usize },
    Selected { paths_read: usize },
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceDiffRead {
    Read { diff: Box<DiffRead> },
    Creating,
    Archived { branch: crate::model::BranchName },
    Archiving,
    Restoring,
    BaseChanged,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiffRead {
    pub workspace: WorkspaceId,
    pub base: String,
    pub machine: Option<Machine>,
    pub page: Option<DiffPage>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Machine {
    Starting,
    NotConnected,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiffPage {
    pub observed_at_ms: i64,
    pub base_commit: CommitId,
    pub total_files: u64,
    pub lines: LineCounts,
    pub files: Vec<FileRead>,
    pub remaining: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileRead {
    pub file: ChangedFile,
    pub patch: PatchRead,
    /// The one-based index in the requested paths. All changes at one path travel together.
    pub selected: Option<usize>,
}

/// A worker reading a diff gets either the available lines or the reason it can't show a patch.
#[derive(Clone, Debug, PartialEq)]
pub enum PatchRead {
    Text { patch: String, omitted_lines: usize },
    Binary,
    Unchanged,
    InvalidPathEncoding,
    TooLarge,
    OutOfTime,
    Unknown,
}
