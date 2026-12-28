//! Other worktrees made for a workspace's work, which nothing makes yet. The hub records each, so it goes when the
//! workspace is archived.

use serde::{Deserialize, Serialize};

use super::{BranchName, ChildWorktreeId, Rev, SessionId, SubagentId, WorkspaceId};

/// Lives in `.children/` beside its workspace's own worktree, in a folder named after that worktree's directory. It
/// isn't inside the workspace's own worktree, where it would show in `git status` and go along when archiving moves
/// the worktree aside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildWorktree {
    pub id: ChildWorktreeId,
    pub workspace_id: WorkspaceId,
    /// On the worker's machine. No other of the workspace's worktrees that's there has it, though one removed may.
    pub path: String,
    /// The branch it was made on, which it may have left since.
    pub branch: BranchName,
    pub session_id: SessionId,
    pub made_by: MadeBy,
    pub created_at_ms: i64,
    pub status: ChildStatus,
    pub rev: Rev,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MadeBy {
    Agent,
    /// Sent as `call`, its name from when a subagent was named by the call that started it.
    Subagent {
        #[serde(rename = "call")]
        subagent: SubagentId,
    },
    /// One of the chat's agents, but the hub couldn't tell which.
    Undetermined,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChildStatus {
    /// Recorded before its worker is asked to make it, so a hub that stops meanwhile leaves a record of what may be
    /// there, rather than a worktree nothing knows of.
    Creating,
    Ready,
    /// Its record stays, with its branch, so a worktree can be made on that branch again.
    Removed {
        removed_at_ms: i64,
    },
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_made_one_keeps_the_form_the_hub_saved_and_a_newer_hubs_reads_as_unknown() {
        for (made_by, saved) in [
            (MadeBy::Agent, r#"{"kind":"agent"}"#),
            (MadeBy::Subagent { subagent: "t".into() }, r#"{"kind":"subagent","call":"t"}"#),
            (MadeBy::Undetermined, r#"{"kind":"undetermined"}"#),
        ] {
            assert_eq!(serde_json::to_string(&made_by).unwrap(), saved);
            assert_eq!(serde_json::from_str::<MadeBy>(saved).unwrap(), made_by);
        }
        assert_eq!(serde_json::from_str::<MadeBy>(r#"{"kind":"a_hook"}"#).unwrap(), MadeBy::Unknown);
    }
}
