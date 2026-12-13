use std::hash::Hash;

use protocol::model::{
    AccountId, ChildWorktreeId, FollowId, GithubAccountId, GithubAppId, GithubRepositoryId, ModelListKey, ReferenceAsk,
    RepositoryId, SessionId, WorkspaceId,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::store::Record;

pub(crate) trait Subject: Clone + Eq + Hash + Serialize + DeserializeOwned + Send + Sync {
    fn goes_with(&self) -> Option<GoesWith<'_>>;
}

/// Nothing of an observation is kept while its record isn't there, and it's forgotten once the record goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GoesWith<'a> {
    Workspace(&'a WorkspaceId),
    /// A workspace's own worktree, which goes with its workspace, and as it's archived, and is back once it's
    /// restored.
    Worktree(&'a WorkspaceId),
    ChildWorktree(&'a ChildWorktreeKey),
    Session(&'a SessionKey),
    /// Goes with its session and its workspace too, and as it ends.
    Follow(&'a WaitKey),
    Account(&'a AccountId),
    Repository(&'a RepositoryId),
    GithubAccount(&'a GithubAccountId),
    App(&'a GithubAppId),
    /// Never gone, and goes only as the hub lets go of it.
    Hub,
}

impl<'a> GoesWith<'a> {
    pub(crate) fn workspace(self) -> Option<&'a WorkspaceId> {
        match self {
            GoesWith::Workspace(workspace) | GoesWith::Worktree(workspace) => Some(workspace),
            GoesWith::ChildWorktree(worktree) => Some(&worktree.workspace_id),
            GoesWith::Session(session) => Some(&session.workspace_id),
            GoesWith::Follow(follow) => Some(&follow.workspace_id),
            GoesWith::Account(_)
            | GoesWith::Repository(_)
            | GoesWith::GithubAccount(_)
            | GoesWith::App(_)
            | GoesWith::Hub => None,
        }
    }

    /// `None` for what goes with the hub, which is always there.
    pub(super) fn record(self) -> Option<Record> {
        Some(match self {
            GoesWith::Workspace(id) => Record::Workspace(id.clone()),
            GoesWith::Worktree(id) => Record::Worktree(id.clone()),
            GoesWith::ChildWorktree(key) => Record::ChildWorktree(key.id.clone()),
            GoesWith::Session(key) => Record::Session(key.session_id.clone()),
            GoesWith::Follow(key) => Record::Follow(key.wait.clone()),
            GoesWith::Account(id) => Record::Account(id.clone()),
            GoesWith::Repository(id) => Record::Repository(id.clone()),
            GoesWith::GithubAccount(id) => Record::GithubAccount(id.clone()),
            GoesWith::App(id) => Record::App(*id),
            GoesWith::Hub => return None,
        })
    }
}

impl Subject for WorkspaceId {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::Workspace(self))
    }
}

/// Goes with none of the hub's records, since chips in any chat can name it.
impl Subject for ReferenceAsk {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        None
    }
}

/// Two of the hub's repositories can be linked to one GitHub repository, so it goes with the hub. The hub lets go of it
/// once none is linked.
impl Subject for GithubRepositoryId {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::Hub)
    }
}

impl Subject for protocol::model::GithubUsername {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::Hub)
    }
}

impl Subject for protocol::model::ProviderName {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::Hub)
    }
}

impl Subject for ModelListKey {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::Hub)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct ChildWorktreeKey {
    pub(crate) workspace_id: WorkspaceId,
    pub(crate) id: ChildWorktreeId,
}

impl Subject for ChildWorktreeKey {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::ChildWorktree(self))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct SessionKey {
    pub(crate) workspace_id: WorkspaceId,
    pub(crate) session_id: SessionId,
}

impl Subject for SessionKey {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::Session(self))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct WaitKey {
    pub(crate) workspace_id: WorkspaceId,
    pub(crate) session_id: SessionId,
    pub(crate) wait: FollowId,
}

impl Subject for WaitKey {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::Follow(self))
    }
}

impl Subject for () {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::Hub)
    }
}

impl Subject for AccountId {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::Account(self))
    }
}

impl Subject for RepositoryId {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::Repository(self))
    }
}

impl Subject for GithubAccountId {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::GithubAccount(self))
    }
}

impl Subject for GithubAppId {
    fn goes_with(&self) -> Option<GoesWith<'_>> {
        Some(GoesWith::App(self))
    }
}
