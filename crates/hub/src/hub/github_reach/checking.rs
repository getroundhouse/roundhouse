use std::collections::{HashMap, HashSet};
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use protocol::model::{GithubUsername, Linking, Reach, RepositoryId};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{Instant, MissedTickBehavior};
use tracing::warn;

use super::super::Hub;
use super::reaching::PushesTo;
use crate::github_logins::{DefaultCredential, ProjectCredentials};
use crate::hub::{RepositoryReach, RepositoryUnlinked};
use crate::store::Store;

/// GitHub tells nobody when what an account can do changes, as when an organization approves Roundhouse. By tokio's
/// clock, which doesn't count a Mac's sleep, so a check due while it sleeps comes as late again. *Unconfirmed.*
pub(super) const CHECKED_AGAIN_EVERY: Duration = Duration::from_mins(30);

impl Hub {
    /// Keeps checking each repository's reach on GitHub, once a repository and login rather than once a workspace, with
    /// each repository's checks side by side, never under the logins' lock. A `pushurl` of the checkout's can send its
    /// pushes elsewhere, which this doesn't see. *Unconfirmed.*
    pub(crate) async fn watch_github_reach(self: Arc<Self>) {
        let credential = self.project_credentials();
        Checks::new(self, credential).run().await;
    }
}

/// Only one task runs and records the checks, so no answer can be recorded after a newer one.
pub(super) struct Checks {
    hub: Arc<Hub>,
    credential: watch::Receiver<ProjectCredentials>,
    pushes_to: HashMap<RepositoryId, (protocol::model::ProjectId, PushesTo)>,
    under_way: JoinSet<Checked>,
    /// The number of each repository's newest check. Only its answer is recorded.
    newest: HashMap<RepositoryId, u64>,
    started: u64,
    #[cfg(test)]
    completed: Option<Arc<AtomicUsize>>,
}

struct Checked {
    repo: RepositoryId,
    number: u64,
    reach: Reach,
    answered_at_ms: Option<i64>,
    asked_as: Option<GithubUsername>,
}

impl Checks {
    pub(super) fn new(hub: Arc<Hub>, credential: watch::Receiver<ProjectCredentials>) -> Self {
        Self {
            hub,
            credential,
            pushes_to: HashMap::new(),
            under_way: JoinSet::new(),
            newest: HashMap::new(),
            started: 0,
            #[cfg(test)]
            completed: None,
        }
    }

    #[cfg(test)]
    pub(super) fn with_completed(mut self, completed: Arc<AtomicUsize>) -> Self {
        self.completed = Some(completed);
        self
    }

    pub(super) async fn run(mut self) {
        self.hub.observations_kept_current::<RepositoryReach>().await;
        self.checking().await;
        self.hub.observations_no_longer_kept::<RepositoryReach>().await;
    }

    async fn checking(&mut self) {
        self.pushes_to = self.recorded().await.unwrap_or_default();
        self.read_addresses_left().await;
        let mut again = tokio::time::interval_at(Instant::now() + CHECKED_AGAIN_EVERY, CHECKED_AGAIN_EVERY);
        again.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let credential = self.credential.borrow_and_update().clone();
            // Of another login, so none of their answers is kept.
            self.under_way.abort_all();
            self.check(&credential, self.pushes_to.keys().cloned().collect());
            loop {
                tokio::select! {
                    changed = self.credential.changed() => match changed {
                        Ok(()) => break,
                        Err(_) => return,
                    },
                    () = self.hub.links.read.notified() => {
                        let read = self.newly_read().await;
                        self.check(&credential, read);
                    }
                    _ = again.tick() => self.check(&credential, self.pushes_to.keys().cloned().collect()),
                    Some(checked) = self.under_way.join_next() => match checked {
                        Ok(checked) => {
                            self.keep(checked).await;
                            #[cfg(test)]
                            if let Some(completed) = &self.completed {
                                completed.fetch_add(1, Ordering::SeqCst);
                            }
                        }
                        Err(e) if e.is_cancelled() => {}
                        Err(e) => {
                            warn!(
                                name: "github.reach_unchecked",
                                error = %e,
                                "Couldn't check whether the project account can push to a repository"
                            );
                        }
                    },
                }
            }
        }
    }

    /// One whose address a worker is still to read is checked for the one its last check was of, so it isn't left
    /// unchecked until a worker on the hub's machine links. *Unconfirmed.* One whose last check the hub doesn't hold
    /// isn't checked, since which repository it is can't be told. `None` if the store can't say.
    async fn recorded(&self) -> Option<HashMap<RepositoryId, (protocol::model::ProjectId, PushesTo)>> {
        let read = |store: &Store| Ok((store.list_repositories()?, store.repos_to_read()?));
        let (repos, to_read) = match self.hub.blocking(read).await {
            Ok(recorded) => recorded,
            Err(e) => {
                warn!(
                    name: "github.reach_repositories_unread",
                    error = e.message,
                    "Couldn't read which repositories to check the project account can push to"
                );
                return None;
            }
        };
        let to_read: HashSet<_> = to_read.into_iter().map(|repo| repo.id).collect();
        let observations = &self.hub.observations;
        let held = observations.kept_of::<RepositoryReach>().into_iter();
        let mut checked: HashMap<_, _> = held
            .filter_map(|repo| {
                let repository = observations.value_of::<RepositoryReach>(&repo)?.repository()?.clone();
                Some((repo, repository))
            })
            .collect();
        let named = repos.into_iter().filter_map(|repo| {
            let pushes_to = match (self.hub.github_name_of(&repo), repo.link) {
                (Some(repository), _) => PushesTo::Linked(repository),
                (None, Linking::NotLinked { repository }) => {
                    let why = observations.value_of::<RepositoryUnlinked>(&repo.id);
                    PushesTo::Unlinked { repository, why }
                }
                (None, _) if to_read.contains(&repo.id) => PushesTo::Linked(checked.remove(&repo.id)?),
                (None, Linking::Linked { .. } | Linking::NoAddress | Linking::Unknown) => PushesTo::Nowhere,
            };
            Some((repo.id, (repo.project_id, pushes_to)))
        });
        Some(named.collect())
    }

    /// Has a worker on the hub's machine, if one is running, read the addresses still to be read, if any isn't known
    /// yet, so a repository [`Checks::recorded`] can't tell is checked once its address is read, rather than once a
    /// worker next links.
    async fn read_addresses_left(&self) {
        let to_read = match self.hub.blocking(Store::repos_to_read).await {
            Ok(to_read) => to_read,
            Err(e) => {
                return warn!(
                    name: "github.reach_addresses_unread",
                    error = e.message,
                    "Couldn't read which repositories' addresses are to be read"
                );
            }
        };
        if to_read.iter().any(|repo| !self.pushes_to.contains_key(&repo.id)) {
            self.hub.read_repo_urls_here().await;
        }
    }

    async fn newly_read(&mut self) -> Vec<RepositoryId> {
        let Some(recorded) = self.recorded().await else { return Vec::new() };
        let read = recorded.iter().filter(|&(repo, pushes_to)| self.pushes_to.get(repo) != Some(pushes_to));
        let read = read.map(|(repo, _)| repo.clone()).collect();
        self.pushes_to = recorded;
        read
    }

    /// Each on its own task, so a GitHub that doesn't answer for one holds up none of the others. None while the
    /// hub doesn't know the default's username, which each answer names.
    fn check(&mut self, credentials: &ProjectCredentials, repos: Vec<RepositoryId>) {
        for repo in repos {
            let Some((project, pushes_to)) = self.pushes_to.get(&repo).cloned() else { continue };
            let credential = credentials.for_project(&project);
            if matches!(credential, DefaultCredential::Unnamed { .. }) {
                continue;
            }
            self.started += 1;
            let number = self.started;
            self.newest.insert(repo.clone(), number);
            let (hub, credential) = (Arc::clone(&self.hub), credential.clone());
            let asked_as = match &credential {
                DefaultCredential::Account { username, .. } => Some(username.clone()),
                DefaultCredential::NoAccount { .. }
                | DefaultCredential::Unnamed { .. }
                | DefaultCredential::Blocked { .. } => None,
            };
            self.under_way.spawn(async move {
                let (reach, asked) = super::reaching::reach(&hub.github, pushes_to, &credential).await;
                let answered_at_ms = (asked && reach.answered_for().is_some()).then(|| hub.now_ms());
                Checked { repo, number, reach, answered_at_ms, asked_as }
            });
        }
    }

    /// Keeps what `checked` found, unless a newer check of its repository has started, or what workers are given has
    /// changed. Nor does it when GitHub didn't answer and the hub holds GitHub's answer for the same repository and
    /// account, since a failed ask says nothing of it. With none held, it's that the hub couldn't tell, never that it
    /// can't push. *Unconfirmed.*
    async fn keep(&self, checked: Checked) {
        let changed = self.credential.has_changed().unwrap_or(true);
        if changed || self.newest.get(&checked.repo) != Some(&checked.number) {
            return;
        }
        let Checked { repo, reach, answered_at_ms, asked_as, .. } = checked;
        if let Reach::CouldntTell { repository, .. } = &reach
            && let Some(asked_as) = &asked_as
            && let Some(kept) = self.hub.observations.value_of::<RepositoryReach>(&repo)
            && kept.answered_for() == Some((repository, asked_as))
        {
            return;
        }
        match answered_at_ms {
            Some(answered_at_ms) => self.hub.observation_read::<RepositoryReach>(repo, reach, answered_at_ms).await,
            None => self.hub.observation_worked_out::<RepositoryReach>(repo, reach, self.hub.now_ms()).await,
        };
    }
}
