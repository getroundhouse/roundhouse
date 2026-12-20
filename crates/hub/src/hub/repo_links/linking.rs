use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use github::{Leaving, RepositoryAnswer, RepositoryAsk, RepositoryFound};
use protocol::client::ApiError;
use protocol::model::{AddressForm, GithubRepositoryId, GithubToken, RepoLink, Repository, RepositoryId, Unlinked};
use tokio::sync::{Mutex as AsyncMutex, Notify};
use tokio::time::{Instant, MissedTickBehavior};
use tracing::warn;

use crate::hub::{GithubRepository, Hub, RepositoryUnlinked};
use crate::store::{RepoToLink, Store};

/// GitHub tells nobody when a repository is renamed, moved or transferred, so it's read again though nothing changed.
/// As often as the check of a push, at one query for every hundred repositories. *Unconfirmed.*
const READ_AGAIN_EVERY: Duration = Duration::from_mins(30);

/// The passes of [`Hub::link_repos`] that link projects to GitHub's repositories.
#[derive(Default)]
pub(crate) struct Passes {
    /// Asks for a pass.
    pub(in crate::hub) wanted: Notify,
    /// Says a pass is done.
    pub(in crate::hub) read: Notify,
    /// Held by an add from keeping what GitHub said of its repository until the project's record is written, and by a
    /// pass from reading which repositories are linked until it has forgotten what GitHub said of the rest, so a pass
    /// never forgets what an add has just kept. Taken before the lock every observation's change takes.
    pub(in crate::hub) adding: AsyncMutex<()>,
}

impl Hub {
    /// Where `again` says so, also reads as it starts and every [`READ_AGAIN_EVERY`], as every hub but a test's does.
    pub(crate) async fn watch_repo_links(self: Arc<Self>, again: bool) {
        if again {
            self.observations_kept_current::<GithubRepository>().await;
            self.observations_kept_current::<RepositoryUnlinked>().await;
        }
        let mut credential = self.git_credential();
        let mut every = tokio::time::interval_at(Instant::now() + READ_AGAIN_EVERY, READ_AGAIN_EVERY);
        every.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut look = again;
        loop {
            credential.borrow_and_update();
            if look {
                self.link_repos().await;
                self.links.read.notify_one();
            }
            look = true;
            tokio::select! {
                changed = credential.changed() => if changed.is_err() {
                    break;
                },
                () = self.links.wanted.notified() => {}
                _ = every.tick(), if again => {}
            }
        }
        if again {
            self.observations_no_longer_kept::<GithubRepository>().await;
            self.observations_no_longer_kept::<RepositoryUnlinked>().await;
        }
    }

    /// One no account finds keeps why it isn't linked as its observation, in GitHub's words to the first account. One
    /// that's linked and that no account sees now keeps its link, and what GitHub said of it last.
    pub(super) async fn link_repos(&self) {
        let Some((mut finding, linked)) = self.read_links_forgetting_the_rest().await else { return };
        let (logins, clock) = (Arc::clone(&self.github_logins), self.clock().clone());
        let readers = match crate::hub::off_thread(move || logins.readers(clock.now_ms())).await {
            Ok(readers) => readers,
            Err(e) => {
                return warn!(
                    name: "repo.link_readers_unread",
                    error = e.message,
                    "Couldn't read which GitHub accounts to link repositories as"
                );
            }
        };
        let mut reading: Vec<GithubRepositoryId> = linked.into_iter().collect();
        let mut heard: HashMap<RepositoryId, Unlinked> = HashMap::new();
        for (_, token) in &readers {
            if finding.is_empty() && reading.is_empty() {
                break;
            }
            (finding, reading) = self.read_as(token, finding, reading, &mut heard).await;
        }
        for repo in finding {
            let why = match heard.remove(&repo.id) {
                _ if readers.is_empty() => Unlinked::NoAccount,
                Some(why) => why,
                None => Unlinked::CouldntTell { why: "GitHub said nothing of the repository".to_owned() },
            };
            self.observation_read::<RepositoryUnlinked>(repo.id, why, self.now_ms()).await;
        }
    }

    /// The repositories to find on GitHub and those linked, having forgotten what GitHub said of every other. `None`
    /// once it has said why the store couldn't be read.
    async fn read_links_forgetting_the_rest(&self) -> Option<(Vec<RepoToLink>, BTreeSet<GithubRepositoryId>)> {
        let _adding = self.links.adding.lock().await;
        let read = |store: &Store| Ok((store.repos_to_link()?, store.github_links()?));
        let (finding, linked) = match self.blocking(read).await {
            Ok(read) => read,
            Err(e) => {
                warn!(name: "repo.links_unread", error = e.message, "Couldn't read which repositories to link to GitHub");
                return None;
            }
        };
        self.observations_gone_where::<GithubRepository>(|id| !linked.contains(id)).await;
        Some((finding, linked))
    }

    /// Returns what it didn't find, keeping why in `heard`. A failure wins over anything said before, since asking
    /// again may find it.
    async fn read_as(
        &self,
        token: &GithubToken,
        finding: Vec<RepoToLink>,
        reading: Vec<GithubRepositoryId>,
        heard: &mut HashMap<RepositoryId, Unlinked>,
    ) -> (Vec<RepoToLink>, Vec<GithubRepositoryId>) {
        let named = finding.iter().map(|repo| RepositoryAsk::Named(repo.repository.clone()));
        let asks: Vec<_> = named.chain(reading.iter().cloned().map(RepositoryAsk::Id)).collect();
        let read = self.github.read_repositories(token, &asks, Leaving::ForOthers).await;
        let read_at_ms = self.now_ms();
        let mut answers = read.answers.into_iter();
        let mut still_finding = Vec::new();
        for (repo, answer) in finding.into_iter().zip(answers.by_ref()) {
            match answer {
                Ok(RepositoryAnswer::Found(found)) => self.link(repo, found, read_at_ms).await,
                Ok(RepositoryAnswer::NotFound { said }) => {
                    heard.entry(repo.id.clone()).or_insert(Unlinked::NotFound { said });
                    still_finding.push(repo);
                }
                Err(e) => {
                    heard.insert(repo.id.clone(), Unlinked::CouldntTell { why: e.message });
                    still_finding.push(repo);
                }
            }
        }
        let mut still_reading = Vec::new();
        for (id, answer) in reading.into_iter().zip(answers) {
            match answer {
                Ok(RepositoryAnswer::Found(RepositoryFound { id, said })) => {
                    self.observation_read::<GithubRepository>(id, said, read_at_ms).await;
                }
                Ok(RepositoryAnswer::NotFound { .. }) | Err(_) => still_reading.push(id),
            }
        }
        (still_finding, still_reading)
    }

    async fn link(&self, repo: RepoToLink, found: RepositoryFound, read_at_ms: i64) {
        let RepositoryFound { id, said } = found;
        let link = RepoLink::Github { id: id.clone(), by: AddressForm::of(&repo.url) };
        // First, so a client that's told of the link has what it's called.
        self.observation_read::<GithubRepository>(id, said, read_at_ms).await;
        let RepoToLink { id, url, .. } = repo;
        let linking = id.clone();
        self.announce_repo(self.blocking(move |store| store.link_repo(&linking, &url, &link)).await).await;
        self.observation_gone::<RepositoryUnlinked>(id).await;
    }

    async fn announce_repo(&self, changed: Result<Option<Repository>, ApiError>) {
        match changed {
            Ok(Some(repo)) => self.announce_repository(repo).await,
            Ok(None) => {}
            Err(e) => warn!(name: "repo.link_unkept", error = e.message, "Couldn't keep a repository's link"),
        }
    }
}
