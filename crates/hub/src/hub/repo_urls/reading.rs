use std::sync::Arc;
use std::time::Duration;

use protocol::client::HubNotice;
use protocol::model::{RepoUrl, WorkspaceId};
use protocol::provider::WorkerFilesystem;
use protocol::worker::{ReadRepoUrl, RepoUrlReply};
use tracing::{info, warn};

use super::super::Hub;
use crate::store::{RepoToRead, Store};
use crate::worker_link::WorkerLink;

/// Git reads an address in a moment, so only a stuck worker takes this long. Not one of [`crate::Timers`], since no
/// test from outside would sit through it.
pub(super) const READ_WITHIN: Duration = Duration::from_secs(10);

impl Hub {
    /// One whose placement can't be read, as one removed meanwhile, counts as elsewhere, so a read never fails a link
    /// opening.
    async fn workspace_shares_hub_filesystem(&self, workspace: &WorkspaceId) -> bool {
        self.workspace_placement(workspace)
            .await
            .is_ok_and(|placement| placement.environment.filesystem == WorkerFilesystem::Hub)
    }

    pub(crate) async fn read_repo_urls(self: Arc<Self>, workspace: WorkspaceId, link: Arc<WorkerLink>) {
        if self.workspace_shares_hub_filesystem(&workspace).await {
            self.read_repo_urls_by(&link).await;
        }
    }

    /// No worker is started for it, so with none running here, the next to link reads the address.
    pub(in super::super) async fn read_repo_urls_here(self: &Arc<Self>) {
        if let Some(link) = self.worker_here().await {
            let hub = Arc::clone(self);
            tokio::spawn(async move { hub.read_repo_urls_by(&link).await });
        }
    }

    pub(super) async fn worker_here(&self) -> Option<Arc<WorkerLink>> {
        let open: Vec<_> = self
            .workers
            .lock()
            .iter()
            .filter(|(_, link)| link.is_open())
            .map(|(id, link)| (id.clone(), Arc::clone(link)))
            .collect();
        for (id, link) in open {
            if self.workspace_shares_hub_filesystem(&id).await {
                return Some(link);
            }
        }
        None
    }

    async fn read_repo_urls_by(&self, link: &WorkerLink) {
        let to_read = match self.blocking(Store::repos_to_read).await {
            Ok(to_read) => to_read,
            Err(e) => {
                return warn!(
                    name: "repo.urls_unfound",
                    error = e.message,
                    "Couldn't find which repositories' addresses to read"
                );
            }
        };
        for repo in to_read {
            self.read_repo_url(link, repo).await;
        }
    }

    async fn read_repo_url(&self, link: &WorkerLink, repo: RepoToRead) {
        let RepoToRead { id, name, checkout } = repo;
        let url = match tokio::time::timeout(READ_WITHIN, link.call(ReadRepoUrl { path: checkout.clone() })).await {
            Ok(Ok(RepoUrlReply { url })) => url,
            Ok(Err(e)) => {
                warn!(
                    name: "repo.url_unread",
                    repo = name,
                    link = %link,
                    checkout = %checkout,
                    error = e.message,
                    "A worker couldn't read where a checkout fetches from"
                );
                return;
            }
            Err(_) => {
                warn!(
                    name: "repo.url_unsaid",
                    repo = name,
                    link = %link,
                    checkout = %checkout,
                    within = ?READ_WITHIN,
                    "A worker didn't say in time where a checkout fetches from"
                );
                return;
            }
        };
        let said = url.as_ref().map_or_else(|| "no address".to_owned(), RepoUrl::to_string);
        match self.blocking(move |store| store.read_repo_url(&id, &checkout, url.as_ref())).await {
            Ok(changed) => {
                if let Some(repo) = changed {
                    info!(
                        name: "repo.url_read",
                        repo = name,
                        link = %link,
                        said,
                        "A worker read where a checkout fetches from"
                    );
                    self.notify(HubNotice::Repo(repo));
                }
                self.links_wanted.notify_one();
            }
            Err(e) => {
                warn!(
                    name: "repo.url_unkept",
                    repo = name,
                    link = %link,
                    error = e.message,
                    "Couldn't keep the address a worker read"
                );
            }
        }
    }
}
