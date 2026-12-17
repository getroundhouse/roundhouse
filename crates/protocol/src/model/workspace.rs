use serde::{Deserialize, Serialize};

use super::{
    BranchName, CommentDraft, InstanceId, ProjectId, ProviderName, PullRequestLink, PullRequestLinked, RepositoryId,
    Rev, StartedBy, Title, TitleSource, WorkspaceId, pull_request,
};

pub const PORTS_PER_WORKSPACE: u16 = 10;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceStatus {
    Creating,
    Ready,
    /// Set from the moment archiving is asked until its worktree is removed. Back to `Ready` if anything on the way
    /// refuses or fails.
    Archiving,
    Archived,
    /// Set from the moment restoring is asked. Back to `Archived` if making its worktree again fails.
    Restoring,
    #[serde(other)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveFilter {
    #[n(1)]
    Hide,
    #[default]
    #[n(2)]
    Show,
    #[n(3)]
    Only,
}

impl ArchiveFilter {
    pub const ALL: [ArchiveFilter; 3] = [ArchiveFilter::Show, ArchiveFilter::Hide, ArchiveFilter::Only];

    /// One still being made isn't listed, since there's nothing to open yet. One being archived is listed as it was
    /// until it's gone, and one being restored until it's back.
    pub fn lists(self, status: WorkspaceStatus) -> bool {
        use ArchiveFilter::{Hide, Only, Show};
        use WorkspaceStatus::{Archived, Archiving, Creating, Ready, Restoring, Unknown};
        match (self, status) {
            (Hide | Show, Ready | Archiving) | (Show | Only, Archived | Restoring) => true,
            (_, Creating | Unknown) | (Hide, Archived | Restoring) | (Only, Ready | Archiving) => false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub id: WorkspaceId,
    #[serde(rename = "repo_id")]
    pub project_id: ProjectId,
    /// Absent on a hub where each project has only one repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_id: Option<RepositoryId>,
    /// The folder its branches go in, `CONDUCTOR_WORKSPACE_NAME`, and its worktree's directory, unless the workspace
    /// has its own machine. Unique in its project, and never changes once it's ready, since renaming a worktree
    /// under a running agent would break it.
    pub name: String,
    /// The branch it started on, `euston/start` for `euston`, or `euston` itself for one made before its branches went
    /// in a folder. Once it's archived, the branch it had checked out, which restoring checks out again.
    pub branch: BranchName,
    /// Such as `origin/main`. Diffs are taken against this.
    pub base_ref: Option<String>,
    /// On the worker's machine. `None` until the worker has created it.
    pub path: Option<String>,
    pub status: WorkspaceStatus,
    pub provider: ProviderName,
    pub instance_id: InstanceId,
    pub created_at_ms: i64,
    #[serde(default, skip_serializing_if = "StartedBy::is_person")]
    pub started_by: StartedBy,
    pub archived_at_ms: Option<i64>,
    /// When the person last made it, made a chat in it, or sent one of its agents something, by the hub's clock.
    /// `None` from a hub that doesn't keep it.
    #[serde(default)]
    pub user_active_at_ms: Option<i64>,
    pub setup: SetupStatus,
    /// The first of the [`PORTS_PER_WORKSPACE`] ports set aside for this workspace.
    pub port_base: u16,
    pub rev: Rev,
    /// `None` until its first prompt or a rename.
    #[serde(default, deserialize_with = "Title::deserialize_optional")]
    pub title: Option<Title>,
    #[serde(default)]
    pub title_source: TitleSource,
    /// `None` until the hub has looked, and again once GitHub shows no repository where it found none.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "pull_request::deserialize_looked")]
    pub pull_request_link: Option<PullRequestLinked>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment_draft: Option<CommentDraft>,
    /// The branch `pull_request_link` is for. `None` before the hub kept it, when HEAD was detached, and while
    /// `pull_request_link` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_branch: Option<BranchName>,
}

impl Workspace {
    pub fn pull_request_linked(&self) -> Option<&PullRequestLink> {
        self.pull_request_link.as_ref().and_then(|linked| linked.link.as_ref())
    }

    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }

    /// Only what the person did counts, so it doesn't move as its agents work or reply.
    pub fn last_active_at_ms(&self) -> i64 {
        self.user_active_at_ms.map_or(self.created_at_ms, |at| at.max(self.created_at_ms))
    }

    /// The order a hub lists workspaces in, and a client keeps them.
    pub fn oldest_first(&self, other: &Workspace) -> std::cmp::Ordering {
        (self.created_at_ms, &self.id).cmp(&(other.created_at_ms, &other.id))
    }
}

/// Copying local files counts, even with no script to run.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SetupStatus {
    #[default]
    #[n(1)]
    NotStarted,
    #[n(2)]
    Running,
    #[n(3)]
    Succeeded,
    /// The workspace is still usable. The code is `None` if the script was stopped, or never finished.
    #[n(4)]
    Failed {
        #[n(1)]
        code: Option<i32>,
    },
    #[serde(other)]
    #[n(5)]
    Unknown,
}
