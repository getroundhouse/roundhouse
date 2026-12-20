use serde::{Deserialize, Serialize};

use super::{BranchName, CommitId, RemoteName, RepoUrl};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Branches {
    pub head: Head,
    /// Each branch the worktree's reflog says it has had checked out that still exists, the one checked out now
    /// included, so one checked out from a terminal counts.
    pub had: Vec<Branch>,
}

impl Branches {
    /// `None` when HEAD is detached or its branch has no commit yet.
    pub fn checked_out(&self) -> Option<&Branch> {
        let Head::Branch { name } = &self.head else { return None };
        self.had.iter().find(|branch| &branch.name == name)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Head {
    /// A branch, which is in [`Branches::had`] once it has a commit.
    Branch { name: BranchName },
    /// Such as `origin/main` checked out to look at it, or a rebase under way.
    Detached { commit: CommitId },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: BranchName,
    pub tip: CommitId,
    /// `None` until it's pushed with `-u` or told another way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<Upstream>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    /// `.` for a branch of the same repository.
    pub remote: RemoteName,
    /// Needn't be the local branch's name, as with `git push -u origin euston:euston/fix-the-header`.
    pub name: BranchName,
    /// As of the last push or fetch. `None` before the first, and once a fetch finds it deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip: Option<CommitId>,
    /// As `git remote get-url` gives it, without any credential, and which can be a fork's. `None` for `.`, and for a
    /// remote git has no address for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<RepoUrl>,
    /// `None` while there's no `tip`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apart: Option<Apart>,
}

/// In commits, as of the last push or fetch.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Apart {
    pub ahead: u32,
    pub behind: u32,
}
