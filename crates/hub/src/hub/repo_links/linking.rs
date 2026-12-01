use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use github::{Leaving, RepositoryAnswer, RepositoryAsk, RepositoryFound};
use protocol::client::{ApiError, HubNotice};
use protocol::model::{AddressForm, GithubRepositoryId, GithubToken, Repo, RepoId, RepoLink, Unlinked};
use tokio::time::{Instant, MissedTickBehavior};
use tracing::warn;

use crate::hub::{GithubRepository, Hub, RepositoryUnlinked};
use crate::store::{RepoToLink, Store, now_ms};

/// How often the hub reads again what GitHub says of each linked repository, and looks again for the links it lacks,
/// though nothing it knows of has changed, since a repository is renamed, moved to another owner or given to an
/// account on GitHub, which says so to nobody. As often as the check of a push, at one query for every hundred
/// repositories. *Unconfirmed.*
const READ_AGAIN_EVERY: Duration = Duration::from_mins(30);

impl Hub {
    /// Looks for the links the hub's repositories lack, and reads what GitHub says of each linked one, until the hub
    /// stops: as what a link may be found by changes, which is a worker reading an address and a GitHub account
    /// changing, and as the default or its login changes. Where `again` says so, also as it starts and every
    /// [`READ_AGAIN_EVERY`], and what it reads is then current meanwhile, since it's read again each half hour, as
    /// every hub but a test's that isn't about it does. Each time, it tells the check of reach, which goes by the links.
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
                self.links_read.notify_one();
            }
            look = true;
            tokio::select! {
                changed = credential.changed() => if changed.is_err() {
                    break;
                },
                () = self.links_wanted.notified() => {}
                _ = every.tick(), if again => {}
            }
        }
        if again {
            self.observations_no_longer_kept::<GithubRepository>().await;
            self.observations_no_longer_kept::<RepositoryUnlinked>().await;
        }
    }

    /// Asks GitHub, as each connected account in turn, the default's first, which repository each repository's address
    /// on github.com names, where it isn't linked, and what's said of each linked one now, until one account has
    /// answered for each. Links each found, and keeps what GitHub says of each as its observation. One no account finds
    /// keeps why it isn't linked as its observation: no account to ask as, GitHub failing for one of them, or none of
    /// them seeing it, in the words GitHub said that in to the first. One that's linked and that no account sees now
    /// keeps its link, and what GitHub said of it last.
    /// What GitHub said of one no repository is linked to now is let go of.
    pub(super) async fn link_repos(&self) {
        let read = |store: &Store| Ok((store.repos_to_link()?, store.github_links()?));
        let (mut finding, linked) = match self.blocking(read).await {
            Ok(read) => read,
            Err(e) => {
                return warn!(
                    name: "repo.links_unread",
                    error = e.message,
                    "Couldn't read which repositories to link to GitHub"
                );
            }
        };
        self.forget_unlinked_said(&linked).await;
        let logins = Arc::clone(&self.github_logins);
        let readers = match crate::hub::off_thread(move || logins.readers(now_ms())).await {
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
        let mut heard: HashMap<RepoId, Unlinked> = HashMap::new();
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
            self.observation_read::<RepositoryUnlinked>(repo.id, why, now_ms()).await;
        }
    }

    /// Lets go of what GitHub said of each repository on GitHub that none of the hub's is linked to now, as `linked`
    /// says, since nothing reads it again.
    async fn forget_unlinked_said(&self, linked: &BTreeSet<GithubRepositoryId>) {
        self.observations_gone_where::<GithubRepository>(|id| !linked.contains(id)).await;
    }

    /// Reads `finding` by their names and `reading` by their IDs as `token`, links and keeps what it finds, and returns
    /// what it didn't find, for the next account to read, keeping why in `heard`: that GitHub failed for one, over
    /// anything said before, since asking again may find it, or else what GitHub said first of having none.
    async fn read_as(
        &self,
        token: &GithubToken,
        finding: Vec<RepoToLink>,
        reading: Vec<GithubRepositoryId>,
        heard: &mut HashMap<RepoId, Unlinked>,
    ) -> (Vec<RepoToLink>, Vec<GithubRepositoryId>) {
        let named = finding.iter().map(|repo| RepositoryAsk::Named(repo.repository.clone()));
        let asks: Vec<_> = named.chain(reading.iter().cloned().map(RepositoryAsk::Id)).collect();
        let read = self.github.read_repositories(token, &asks, Leaving::ForOthers).await;
        let read_at_ms = now_ms();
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

    /// Links `repo` to `found`, by the form of address it was found by, keeps what GitHub says of it, and forgets why it
    /// wasn't linked.
    async fn link(&self, repo: RepoToLink, found: RepositoryFound, read_at_ms: i64) {
        let RepositoryFound { id, said } = found;
        let link = RepoLink::Github { id: id.clone(), by: AddressForm::of(&repo.url) };
        // First, so a client that's told of the link has what it's called.
        self.observation_read::<GithubRepository>(id, said, read_at_ms).await;
        let RepoToLink { id, url, .. } = repo;
        let linking = id.clone();
        self.announce_repo(self.blocking(move |store| store.link_repo(&linking, &url, &link)).await);
        self.observation_gone::<RepositoryUnlinked>(id).await;
    }

    /// Tells every client of a repository's record that `changed`, if it did.
    fn announce_repo(&self, changed: Result<Option<Repo>, ApiError>) {
        match changed {
            Ok(Some(repo)) => self.notify(HubNotice::Repo(repo)),
            Ok(None) => {}
            Err(e) => warn!(name: "repo.link_unkept", error = e.message, "Couldn't keep a repository's link"),
        }
    }
}
