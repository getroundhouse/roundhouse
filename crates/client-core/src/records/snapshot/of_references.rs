//! What an issue or a pull request a chat names is to the chat's workspace: what it's called there, and which of the
//! hub's workspaces it's the pull request of.

use protocol::client::chat_references::{ChatReference, Reference};
use protocol::model::{
    ChatId, GithubRepositoryName, IssueNumber, PullRequestNumber, ReferenceAsk, ReferenceSaid, WorkspaceId,
};

use super::Snapshot;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tie {
    /// In none of the hub's workspaces, or an issue.
    None,
    /// The pull request of the chat's workspace.
    ThisOne { branch: String },
    /// Another workspace's pull request.
    Elsewhere { id: WorkspaceId, name: String, branch: String, archived: bool },
}

impl Snapshot {
    pub fn chat_reference(&self, id: &ChatId) -> Option<&ChatReference> {
        match &**self.chat_references.get(id)? {
            Reference::Found(chat) => Some(chat),
            Reference::Missing(_) => None,
        }
    }

    /// A pending read is not evidence that a link leads nowhere.
    pub fn chat_missing(&self, id: &ChatId) -> bool {
        matches!(self.chat_references.get(id).map(AsRef::as_ref), Some(Reference::Missing(_)))
    }

    /// `#1021` in the repository `workspace` is on, as GitHub last called the one its project is linked to, and
    /// `owner/name#41` in another.
    pub fn reference_label(&self, workspace: &WorkspaceId, ask: &ReferenceAsk) -> String {
        let (repository, number) = (ask.repository.as_str(), ask.number);
        if self.workspace_repository(workspace).is_some_and(|own| own.as_str().eq_ignore_ascii_case(repository)) {
            format!("#{number}")
        } else {
            format!("{repository}#{number}")
        }
    }

    /// What's numbered `number` in the repository `workspace` is on, as a follow names its pull requests. `None` until
    /// the workspace's project is known to be linked to one on GitHub.
    pub fn in_workspace_repository(&self, workspace: &WorkspaceId, number: PullRequestNumber) -> Option<ReferenceAsk> {
        let number = IssueNumber::try_from(number.get()).ok()?;
        Some(ReferenceAsk { repository: self.workspace_repository(workspace)?.clone(), number })
    }

    fn workspace_repository(&self, workspace: &WorkspaceId) -> Option<&GithubRepositoryName> {
        let workspace = self.workspace(workspace)?;
        let link = match &workspace.repository_id {
            Some(id) => &self.repository(id)?.link,
            None => &self.project(&workspace.project_id)?.link,
        };
        self.github_name(link)
    }

    /// Which of the hub's workspaces `reference` is the pull request of, as `workspace` sees it.
    pub fn reference_tie(&self, workspace: &WorkspaceId, reference: &ReferenceSaid) -> Tie {
        let Some(about) = reference.about() else { return Tie::None };
        // This workspace, then one that isn't archived, then the newest archived, since a pull request can be in
        // several.
        let Some(tied) = (self.workspaces().iter())
            .filter(|tied| tied.pull_request_linked().is_some_and(|link| link.url == about.url))
            .max_by_key(|tied| (tied.id == *workspace, tied.archived_at_ms.is_none(), tied.archived_at_ms))
        else {
            return Tie::None;
        };
        let branch = tied.branch.to_string();
        if tied.id == *workspace {
            return Tie::ThisOne { branch };
        }
        let name = tied.title.as_ref().map_or_else(|| tied.name.clone(), ToString::to_string);
        Tie::Elsewhere { id: tied.id.clone(), name, branch, archived: tied.archived_at_ms.is_some() }
    }
}
