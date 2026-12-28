use serde::{Deserialize, Serialize};

use super::ChatSummary;
use crate::model::{
    BranchName, CommitId, FollowId, MergeState, PrState, ProjectId, Review, SetupStatus, StartedBy, Title, WorkspaceId,
    WorkspaceStatus,
};

pub const MOST_LISTED: usize = 100;
/// Measure one compact object, excluding its MCP envelope and text mirror.
pub const TARGET_ANSWER_BYTES: usize = 10_000;

#[derive(Clone, Debug, PartialEq)]
pub struct ListWorkspaces {
    pub project_id: Option<ProjectId>,
    pub status: Vec<ListedStatus>,
    pub started_by_me: bool,
    pub archived: bool,
    pub chats: ListedChats,
    pub before: Option<WorkspaceId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListedChats {
    #[default]
    Open,
    All,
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
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReadWorkspace {
    pub workspace: WorkspaceId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspacesListed {
    pub total: usize,
    pub matched: usize,
    pub workspaces: Vec<WorkspaceRead>,
    /// Older matches beyond this page. The caller can return a shorter page.
    pub remaining: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectSummary {
    pub id: ProjectId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceRead {
    pub project: Option<ProjectSummary>,
    pub workspace: WorkspaceId,
    pub name: String,
    pub title: Option<Title>,
    pub branch: BranchName,
    pub base: Option<String>,
    pub repository: Option<String>,
    pub started_by: StartedBy,
    pub state: WorkspaceStatus,
    pub archived_at_ms: Option<i64>,
    pub setup: SetupStatus,
    pub chats: Vec<ChatSummary>,
    pub followed_by_you: Vec<FollowId>,
    pub pull_request: CachedPullRequest,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CachedPullRequest {
    Found { summary: Box<PullRequestRead> },
    Absent,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PullRequestRead {
    pub number: u64,
    pub state: PrState,
    pub draft: bool,
    pub queued: bool,
    pub merge_state: MergeState,
    pub review: Review,
    pub observed_at_ms: i64,
    pub checks: Option<ChecksRead>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChecksRead {
    pub revision: Option<CommitId>,
    pub observed_at_ms: i64,
    pub requirements_known: bool,
    pub passed: usize,
    pub pending: usize,
    pub unknown: usize,
    pub failed: Vec<String>,
}
