//! A comparison belongs to one view. It never replaces the workspace's base or its watched summary.
use crate::model::{ChangeSummary, CommitId};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffRange {
    #[n(1)]
    pub base: String,
    /// None includes uncommitted and untracked files in the current worktree.
    #[n(2)]
    pub tip: Option<CommitId>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compared {
    #[n(1)]
    pub summary: ChangeSummary,
    #[n(2)]
    pub tip: Option<CommitId>,
}

/// Use the exact endpoints resolved for the list, even if a branch moves while the file is open.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComparedFile {
    #[n(1)]
    pub base: CommitId,
    #[n(2)]
    pub tip: Option<CommitId>,
    #[n(3)]
    pub file: String,
    #[n(4)]
    pub from: Option<String>,
    #[n(5)]
    pub untracked: bool,
    #[n(6)]
    pub first_line: u32,
}

#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BaseChoices {
    #[n(1)]
    pub default: Option<String>,
    #[n(2)]
    pub local: Option<LocalBase>,
    #[n(3)]
    pub branches: Vec<String>,
    #[n(4)]
    pub remotes: Vec<String>,
    #[n(5)]
    pub tags: Vec<String>,
    #[n(6)]
    pub commit: Option<CommitId>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalBase {
    #[n(1)]
    pub branch: String,
    #[n(2)]
    pub head: CommitId,
    #[n(3)]
    pub upstream: CommitId,
    #[n(4)]
    pub ahead: u32,
    #[n(5)]
    pub behind: u32,
    #[n(6)]
    pub in_use: bool,
}

/// The local branch and both tips the person saw before choosing Update.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateBase {
    #[n(1)]
    pub branch: String,
    #[n(2)]
    pub head: CommitId,
    #[n(3)]
    pub upstream: CommitId,
}

/// Workspace branches appear separately from a person's other local branches.
#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BaseMenu {
    #[n(1)]
    pub choices: BaseChoices,
    #[n(2)]
    pub workspaces: Vec<String>,
}
