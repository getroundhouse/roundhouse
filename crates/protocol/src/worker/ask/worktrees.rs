use serde::{Deserialize, Serialize};

use super::{Answer, Ask, AskReply, WorkerAsk};
use crate::model::{AskKey, BranchName, ChildWorktree, CommitId, GitStatus, WorkName};

/// Another worktree for the workspace's work, which the hub makes and records, so it goes when the workspace is
/// archived. A name that's taken gets `-2`, `-3` and so on, so asking never needs a second try. Asked again with the
/// same `key`, it answers with what it made the first time.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CreateWorktree {
    pub on: NewWorktreeOn,
    pub key: AskKey,
}

impl Ask for CreateWorktree {
    type Answer = WorktreeCreated;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::CreateWorktree(self)
    }
}

/// A hub that doesn't know a kind refuses the ask, rather than make the worktree some other way.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewWorktreeOn {
    /// Named for the work, as `euston/try-the-parser`, from `base` or the commit the workspace's worktree has checked
    /// out.
    NewBranch {
        name: WorkName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<String>,
    },
    /// One of the workspace's branches as it is, such as one a worktree that's been removed was on.
    Existing { branch: BranchName },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorktreeCreated {
    pub worktree: ChildWorktree,
    pub commit: CommitId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copied: Vec<String>,
    /// Problems that didn't stop the worktree being made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl Answer for WorktreeCreated {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::WorktreeCreated(created) = reply else { return Err(reply) };
        Ok(created)
    }
}

/// Keeps its branch and its record. Refused with `Conflict` for the workspace's own worktree, and `NotFound` for any
/// other that isn't the workspace's.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RemoveWorktree {
    pub path: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub force: bool,
}

impl Ask for RemoveWorktree {
    type Answer = WorktreeRemoval;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::RemoveWorktree(self)
    }
}

/// Two kinds of answer, since not removing one says what it would lose, for the agent to read, where an error has only
/// a sentence.
#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "an answer is moved once, as it's read, so boxing the larger kind would only add an allocation"
)]
pub enum WorktreeRemoval {
    Removed(WorktreeRemoved),
    WouldLose(WouldLose),
}

impl Answer for WorktreeRemoval {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        match reply {
            AskReply::WorktreeRemoved(removed) => Ok(Self::Removed(removed)),
            AskReply::WouldLose(lose) => Ok(Self::WouldLose(lose)),
            AskReply::PullRequests(_)
            | AskReply::PullRequest(_)
            | AskReply::Wait(_)
            | AskReply::Follow(_)
            | AskReply::WorktreeCreated(_)
            | AskReply::Worktrees(_)
            | AskReply::DiffComments(_)
            | AskReply::Proposal(_)
            | AskReply::ProjectRead(_)
            | AskReply::AgentLogin(_)
            | AskReply::ToolServer(_)
            | AskReply::ToolAccess(_)
            | AskReply::Browser(_)
            | AskReply::Computer(_)
            | AskReply::WorkspaceStarted(_) => Err(reply),
        }
    }
}

impl From<WorktreeRemoval> for AskReply {
    fn from(removal: WorktreeRemoval) -> Self {
        match removal {
            WorktreeRemoval::Removed(removed) => Self::WorktreeRemoved(removed),
            WorktreeRemoval::WouldLose(lose) => Self::WouldLose(lose),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorktreeRemoved {
    pub worktree: ChildWorktree,
    /// What its git said just before. `None` when it had gone already, or git couldn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<GitStatus>,
}

/// The worktree wasn't removed, since that would lose what `status` says isn't committed or is on no branch. Asking
/// with `force` removes it anyway.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WouldLose {
    pub status: GitStatus,
}

#[derive(Clone, Copy, Debug)]
pub struct ListWorktrees;

impl Ask for ListWorktrees {
    type Answer = Worktrees;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::ListWorktrees
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Worktrees {
    pub own: OwnWorktree,
    /// Oldest first.
    pub children: Vec<ListedChild>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OwnWorktree {
    pub path: String,
    /// `None` when git couldn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<GitStatus>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ListedChild {
    pub worktree: ChildWorktree,
    /// `None` when git couldn't say, as when the worktree has gone without the hub knowing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<GitStatus>,
}

impl Answer for Worktrees {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::Worktrees(worktrees) = reply else { return Err(reply) };
        Ok(worktrees)
    }
}
