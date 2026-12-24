use serde::{Deserialize, Serialize};

use super::ChatSummary;
use crate::model::{
    BranchName, CommitId, FollowId, MergeState, PrState, ProjectId, Review, SetupStatus, StartedBy, Title, WorkspaceId,
    WorkspaceStatus,
};

pub const MOST_LISTED: usize = 100;
/// Measure one compact object, excluding its MCP envelope and text mirror.
pub const TARGET_ANSWER_BYTES: usize = 10_000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ListWorkspaces {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status: Vec<ListedStatus>,
    pub started_by_me: bool,
    pub archived: bool,
    #[serde(default)]
    pub chats: ListedChats,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<WorkspaceId>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ListedChats {
    #[default]
    Open,
    All,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ListedStatus {
    Working,
    Waiting,
    Idle,
    Failed,
    SettingUp,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReadWorkspace {
    pub workspace: WorkspaceId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspacesListed {
    pub total: usize,
    pub matched: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<WorkspaceRead>,
    /// Older matches beyond this page. The caller can return a shorter page.
    pub remaining: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProjectSummary {
    pub id: ProjectId,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceRead {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectSummary>,
    pub workspace: WorkspaceId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "Title::deserialize_optional")]
    pub title: Option<Title>,
    pub branch: BranchName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    pub started_by: StartedBy,
    pub state: WorkspaceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at_ms: Option<i64>,
    pub setup: SetupStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chats: Vec<ChatSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub followed_by_you: Vec<FollowId>,
    pub pull_request: CachedPullRequest,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CachedPullRequest {
    Found {
        summary: Box<PullRequestRead>,
    },
    Absent,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PullRequestRead {
    pub number: u64,
    pub state: PrState,
    pub draft: bool,
    pub queued: bool,
    pub merge_state: MergeState,
    pub review: Review,
    pub observed_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<ChecksRead>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChecksRead {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<CommitId>,
    pub observed_at_ms: i64,
    pub requirements_known: bool,
    pub passed: usize,
    pub pending: usize,
    pub unknown: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<String>,
}
