use std::sync::Arc;

use protocol::client::ApiError;
use protocol::client::github_repositories::{RepositoryOwner, RepositoryOwners};
use protocol::model::GithubAccountId;
use tokio::sync::OnceCell;

use crate::hub::{Hub, InstalledOn, off_thread};

type Available = Vec<(GithubAccountId, github::Owner)>;

/// One discovery per plan, even if a GitHub outage prevents it from completing.
#[derive(Default)]
pub(super) struct Owners(OnceCell<Result<Available, ApiError>>);

impl Owners {
    pub(super) async fn available(&self, hub: &Hub) -> Result<&Available, ApiError> {
        self.0.get_or_init(|| hub.discover_owners()).await.as_ref().map_err(Clone::clone)
    }
}

impl Hub {
    pub(crate) async fn repository_owners(&self) -> Result<RepositoryOwners, ApiError> {
        let owners = self
            .discover_owners()
            .await?
            .into_iter()
            .map(|(account, owner)| RepositoryOwner { account, login: owner.login, internal: owner.internal })
            .collect();
        Ok(RepositoryOwners { owners })
    }

    async fn discover_owners(&self) -> Result<Available, ApiError> {
        let (logins, clock) = (Arc::clone(&self.github_logins), self.clock().clone());
        let readers = off_thread(move || logins.readers(clock.now_ms())).await?;
        let accounts = self.blocking(crate::store::Store::list_github_accounts).await?;
        let mut owners = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut failed = None;
        for (account, token) in readers {
            let installed = accounts.iter().any(|a| a.id == account && a.installation.is_some());
            let on = if installed {
                let Some(login) = self.observation_value::<InstalledOn>(&account) else { continue };
                Some(login)
            } else {
                None
            };
            match self.github.repository_owners(&token, on.as_ref()).await {
                Ok(found) => {
                    for owner in found {
                        if seen.insert(owner.login.as_str().to_ascii_lowercase()) {
                            owners.push((account.clone(), owner));
                        }
                    }
                }
                Err(error) => failed = Some(error),
            }
        }
        if owners.is_empty()
            && let Some(error) = failed
        {
            return Err(error);
        }
        Ok(owners)
    }
}
