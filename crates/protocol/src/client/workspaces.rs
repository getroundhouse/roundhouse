use serde::{Deserialize, Serialize};

use crate::model::WorkspaceId;

/// Fails if work would be lost or the archive script fails, unless `force` is set. The branch is kept.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceArchive {
    pub id: WorkspaceId,
    pub force: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceRestore {
    pub id: WorkspaceId,
}

/// Nothing generated replaces the title typed. It's tidied as [`Title::typed`](crate::model::Title::typed) says, and
/// refused if that leaves nothing or too much.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceRename {
    #[n(1)]
    pub id: WorkspaceId,
    #[n(2)]
    pub title: String,
}

/// Titles the workspace from every prompt its chats have had, by a small model, and replies once that has answered.
/// The new title replaces even one typed, but a title set meanwhile stays. Refused as a conflict unless the workspace
/// is ready and a chat has had a prompt with something typed in it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceRegenerateTitle {
    pub id: WorkspaceId,
}

/// Asks for one file's [`FileDiff`]. Keyed by the file's path and whether it's untracked, since one path can be two
/// entries, as a file taken out of git's index and left in the worktree is, and by where a rename moved it from.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceFileDiff {
    pub id: WorkspaceId,
    pub path: String,
    /// Whether to diff the untracked entry. Otherwise it's the tracked one, or the untracked one where git tracks
    /// nothing there, which is how a worker from before this field answers whatever's asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untracked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// 0, or the `next_line` of the page before.
    #[serde(default)]
    pub first_line: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceSetupLog {
    pub id: WorkspaceId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SetupLog {
    pub text: String,
}

/// Copies local files and runs the setup script again. Refused while setup is running.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceRerunSetup {
    pub id: WorkspaceId,
}
