use serde::{Deserialize, Serialize};

use super::{BranchName, CommitId, RemoteName, RepoUrl};

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Branches {
    #[n(1)]
    pub head: Head,
    /// Each branch the worktree's reflog says it has had checked out that still exists, the one checked out now
    /// included, so one checked out from a terminal counts.
    #[n(2)]
    pub had: Vec<Branch>,
}

impl Branches {
    /// `None` when HEAD is detached or its branch has no commit yet.
    pub fn checked_out(&self) -> Option<&Branch> {
        let Head::Branch { name } = &self.head else { return None };
        self.had.iter().find(|branch| &branch.name == name)
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Head {
    /// A branch, which is in [`Branches::had`] once it has a commit.
    #[n(1)]
    Branch {
        #[n(1)]
        name: BranchName,
    },
    /// Such as `origin/main` checked out to look at it, or a rebase under way.
    #[n(2)]
    Detached {
        #[n(1)]
        commit: CommitId,
    },
    #[serde(other)]
    #[n(3)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    #[n(1)]
    pub name: BranchName,
    #[n(2)]
    pub tip: CommitId,
    /// `None` until it's pushed with `-u` or told another way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub upstream: Option<Upstream>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    /// `.` for a branch of the same repository.
    #[n(1)]
    pub remote: RemoteName,
    /// Needn't be the local branch's name, as with `git push -u origin euston:euston/fix-the-header`.
    #[n(2)]
    pub name: BranchName,
    /// As of the last push or fetch. `None` before the first, and once a fetch finds it deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub tip: Option<CommitId>,
    /// As `git remote get-url` gives it, without any credential, and which can be a fork's. `None` for `.`, and for a
    /// remote git has no address for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub address: Option<RepoUrl>,
    /// `None` while there's no `tip`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub apart: Option<Apart>,
}

/// In commits, as of the last push or fetch.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Apart {
    #[n(1)]
    pub ahead: u32,
    #[n(2)]
    pub behind: u32,
}
