use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Branch, Branches, Linking, RepoUrl, Repository, Unlinked, Workspace, WorkspaceId};
use tracing::warn;

use super::judging::{OwnRepository, PullRequestsIn, Wanted, wanted};
use super::scopes::WaitsRead;
use crate::hub::pull_requests::reading::couldnt_read;
use crate::hub::pull_requests::recording::Found;
use crate::hub::pull_requests::remote::{Waited, waited};
use crate::hub::pull_requests::unseen::OwnUnread;
use crate::hub::{Hub, RepositoryUnlinked};
use crate::store::Store;

pub(in crate::hub::pull_requests) struct WorkspaceRead {
    pub(in crate::hub::pull_requests) own: Result<Found, OwnUnread>,
    pub(in crate::hub::pull_requests) waits: Vec<WaitsRead>,
}

impl WorkspaceRead {
    pub(in crate::hub::pull_requests) fn unread(error: ApiError) -> Self {
        Self { own: Err(error.into()), waits: Vec::new() }
    }
}

pub(in crate::hub::pull_requests) struct Plan {
    pub(in crate::hub::pull_requests) workspace: Workspace,
    pub(in crate::hub::pull_requests) checked_out: Option<Branch>,
    pub(in crate::hub::pull_requests) own: Wanted,
    pub(in crate::hub::pull_requests) waited: Vec<Waited>,
}

impl Plan {
    fn needs_github(&self) -> bool {
        matches!(self.own, Wanted::Heads { .. }) || !self.waited.is_empty()
    }
}

pub(in crate::hub::pull_requests) struct Asking(pub(in crate::hub::pull_requests) Vec<Plan>);

impl Asking {
    /// The first that needs GitHub, whose worker is asked for a machine's token if one is needed.
    pub(in crate::hub::pull_requests) fn first_asked(&self) -> Option<WorkspaceId> {
        self.0.iter().find(|plan| plan.needs_github()).map(|plan| plan.workspace.id.clone())
    }

    pub(in crate::hub::pull_requests) fn needs_github(&self) -> bool {
        self.0.iter().any(Plan::needs_github)
    }

    /// Settles every workspace's read with nothing read, for when none needs GitHub, or else with those that do unread.
    pub(in crate::hub::pull_requests) fn settled(self) -> Vec<(WorkspaceId, WorkspaceRead)> {
        self.failed(&couldnt_read())
    }

    /// For their waits it's a read that may work later, since a login can come back, and only GitHub losing a pull
    /// request ends a wait on it.
    pub(in crate::hub::pull_requests) fn failed(self, error: &ApiError) -> Vec<(WorkspaceId, WorkspaceRead)> {
        let for_waits = ApiError::new(ErrorCode::Worker, error.message.clone());
        let read = |Plan { workspace, own, waited, .. }: Plan| {
            let own = match own {
                Wanted::Nothing { on } => Ok(Found::nothing(on)),
                Wanted::NotKnown => Err(OwnUnread::NotKnown),
                Wanted::Unreadable { error, .. } => Err(error.into()),
                Wanted::Unseen { repository, said, .. } => Err(OwnUnread::Unseen { repository, said }),
                Wanted::Heads { .. } => Err(error.clone().into()),
            };
            let waits =
                waited.into_iter().map(|waited| WaitsRead::failed(waited.repository, for_waits.clone())).collect();
            (workspace.id, WorkspaceRead { own, waits })
        };
        self.0.into_iter().map(read).collect()
    }
}

impl Hub {
    pub(in crate::hub::pull_requests) async fn asking(&self, workspaces: Vec<Workspace>) -> Asking {
        let waits = self.blocking(Store::remote_follows).await.unwrap_or_else(|e| {
            warn!(name: "wait.unread", error = e.message, "Couldn't read which waits to read the pull requests of");
            Vec::new()
        });
        let mut waited = waited(waits.into_iter().map(|wait| self.as_read(wait)).collect());
        let mut plans = Vec::new();
        for workspace in workspaces {
            let repository = match self.repo_of(&workspace).await {
                Ok(repo) => self.pull_requests_in(&repo),
                Err(_) => PullRequestsIn::Nowhere,
            };
            let branches = self.branches_of(&workspace.id);
            let own = wanted(branches.as_ref(), &repository);
            let checked_out = branches.as_ref().and_then(Branches::checked_out).cloned();
            let waited = waited.remove(&workspace.id).unwrap_or_default();
            plans.push(Plan { workspace, checked_out, own, waited });
        }
        Asking(plans)
    }

    /// Where to find the repository's pull requests. For a project on github.com that isn't linked since no connected
    /// account can see it, that's the one its address names, while the project has an account to read as.
    fn pull_requests_in(&self, repo: &Repository) -> PullRequestsIn {
        if let Some(now) = self.github_name_of(repo) {
            let found_as = repo.origin.url().and_then(RepoUrl::on_github);
            return PullRequestsIn::Linked(OwnRepository { now, found_as });
        }
        let Linking::NotLinked { repository } = &repo.link else { return PullRequestsIn::Nowhere };
        match self.observation_value::<RepositoryUnlinked>(&repo.id) {
            Some(Unlinked::NotFound { said }) if self.reading_as(Some(&repo.project_id)).is_ok() => {
                PullRequestsIn::Unseen { repository: repository.clone(), said }
            }
            Some(
                Unlinked::NotFound { .. } | Unlinked::NoAccount | Unlinked::CouldntTell { .. } | Unlinked::Unknown,
            )
            | None => PullRequestsIn::Nowhere,
        }
    }
}
