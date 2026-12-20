use serde::{Deserialize, Serialize};

use crate::model::{ChangedFile, ChangedFileAt, CommitId, LineCounts, WorkspaceId};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReadWorkspaceDiff {
    pub workspace: WorkspaceId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DiffPosition {
    pub base_commit: CommitId,
    pub position: FilePosition,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FilePosition {
    Listed {
        path: String,
        untracked: bool,
        occurrence: usize,
    },
    Selected {
        paths_read: usize,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkspaceDiffRead {
    Read {
        diff: Box<DiffRead>,
    },
    Creating,
    Archived {
        branch: crate::model::BranchName,
    },
    Archiving,
    Restoring,
    BaseChanged,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DiffRead {
    pub workspace: WorkspaceId,
    pub base: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<Machine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<DiffPage>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Machine {
    Starting,
    NotConnected,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DiffPage {
    pub observed_at_ms: i64,
    pub base_commit: CommitId,
    pub total_files: u64,
    pub lines: LineCounts,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileRead>,
    pub remaining: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FileRead {
    pub file: ChangedFile,
    pub patch: PatchRead,
    /// The one-based index in the requested paths. All changes at one path travel together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<usize>,
}

/// A worker reading a diff gets either the available lines or the reason it can't show a patch.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PatchRead {
    Text {
        patch: String,
        omitted_lines: usize,
    },
    Binary,
    Unchanged,
    InvalidPathEncoding,
    TooLarge,
    OutOfTime,
    #[serde(other)]
    Unknown,
}
