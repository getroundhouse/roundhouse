use std::time::Duration;

use protocol::client::github_repositories::{GithubRepositories, GithubRepositoryList};
use protocol::client::records::{RepoAddLinked, RepoToAdd};
use protocol::model::{GithubRepositoryId, Repo, RepoUrl};

use super::Listed;
use crate::{ClientError, refusals};

/// Long enough that a search typed quickly asks the hub once, and not for every key. *Unconfirmed.*
pub const SEARCH_PAUSE: Duration = Duration::from_millis(250);

/// Which search an ask was for, so a reply to one typed over since is dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn(u64);

/// Once `wait` has passed, the view tells [`AddProject::pause_ended`] of `turn`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause {
    pub turn: Turn,
    pub wait: Duration,
}

/// Its reply goes to [`AddProject::read`] with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub turn: Turn,
    pub request: GithubRepositoryList,
}

/// Typing an address adds that rather than what's picked, and picking one empties the address.
#[derive(Clone, Debug)]
pub struct AddProject {
    search: String,
    turn: Turn,
    listed: Listed,
    chosen: Option<GithubRepositoryId>,
    address: String,
    adding: bool,
    failure: Option<String>,
}

impl AddProject {
    /// `accounts` is what [`accounts_connected`](super::accounts_connected) says. With none, nothing is asked for.
    pub fn open(accounts: bool) -> (Self, Option<Ask>) {
        let listed = if accounts { Listed::Reading } else { Listed::NoAccount };
        let opened = Self {
            search: String::new(),
            turn: Turn::default(),
            listed,
            chosen: None,
            address: String::new(),
            adding: false,
            failure: None,
        };
        let ask = accounts.then(|| opened.first_page());
        (opened, ask)
    }

    pub fn listed(&self) -> &Listed {
        &self.listed
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    pub fn chosen(&self) -> Option<&GithubRepositoryId> {
        self.chosen.as_ref()
    }

    pub fn adding(&self) -> bool {
        self.adding
    }

    /// Why adding failed, until something else is picked or typed, or else why the next page couldn't be read, until
    /// the list is replaced.
    pub fn failure(&self) -> Option<&str> {
        let more_failed = match &self.listed {
            Listed::Read { more_failed, .. } => more_failed.as_deref(),
            Listed::NoAccount | Listed::Reading | Listed::Failed(_) => None,
        };
        self.failure.as_deref().or(more_failed)
    }

    pub fn can_add(&self) -> bool {
        !self.adding && (!self.address.trim().is_empty() || self.chosen.is_some())
    }

    /// `None` when the search hasn't changed.
    pub fn search_typed(&mut self, search: &str) -> Option<Pause> {
        if search == self.search {
            return None;
        }
        search.clone_into(&mut self.search);
        self.turn = Turn(self.turn.0 + 1);
        Some(Pause { turn: self.turn, wait: SEARCH_PAUSE })
    }

    /// `None` when more has been typed since, which has its own pause, or with no account to list as.
    pub fn pause_ended(&mut self, turn: Turn) -> Option<Ask> {
        (turn == self.turn && self.listed != Listed::NoAccount).then(|| self.first_page())
    }

    pub fn try_again(&mut self) -> Option<Ask> {
        matches!(self.listed, Listed::Failed(_)).then(|| {
            self.listed = Listed::Reading;
            self.first_page()
        })
    }

    /// `None` while the list shows an earlier search than the one typed, whose pages would go in the wrong list.
    pub fn more(&mut self) -> Option<Ask> {
        let Listed::Read { turn, after: Some(after), reading_more, .. } = &mut self.listed else { return None };
        if *reading_more || *turn != self.turn {
            return None;
        }
        *reading_more = true;
        let request = GithubRepositoryList { search: self.search.trim().to_owned(), after: Some(after.clone()) };
        Some(Ask { turn: self.turn, request })
    }

    /// Drops a reply to a search typed over since. A first page keeps what was picked only if it's still listed.
    pub fn read(&mut self, ask: &Ask, read: Result<GithubRepositories, ClientError>) {
        if ask.turn != self.turn {
            return;
        }
        match (ask.request.after.is_some(), read) {
            (false, Ok(GithubRepositories { repositories, after })) => {
                if !repositories.iter().any(|seen| Some(&seen.id) == self.chosen.as_ref()) {
                    self.chosen = None;
                }
                self.listed =
                    Listed::Read { turn: ask.turn, repositories, after, reading_more: false, more_failed: None };
            }
            (false, Err(e)) => self.listed = Listed::Failed(refusals::couldnt("list the repositories", &e)),
            (true, read) => self.read_more(read),
        }
    }

    /// After a failure it asks for no more, so scrolling to the end doesn't ask again and again.
    fn read_more(&mut self, read: Result<GithubRepositories, ClientError>) {
        let Listed::Read { repositories, after, reading_more, more_failed, .. } = &mut self.listed else { return };
        *reading_more = false;
        match read {
            Ok(page) => {
                repositories.extend(page.repositories);
                *after = page.after;
            }
            Err(e) => {
                *after = None;
                *more_failed = Some(refusals::couldnt("list more of the repositories", &e));
            }
        }
    }

    /// Chooses the repository `id`, in place of any address typed, which the view empties.
    pub fn choose(&mut self, id: GithubRepositoryId) {
        self.chosen = Some(id);
        self.address.clear();
        self.failure = None;
    }

    pub fn address_typed(&mut self, address: &str) {
        address.clone_into(&mut self.address);
        if !address.trim().is_empty() {
            self.chosen = None;
            self.failure = None;
        }
    }

    /// `None` while one is being added, with nothing to add, or for an address that isn't one, with
    /// [`AddProject::failure`] saying why.
    pub fn add(&mut self) -> Option<RepoAddLinked> {
        if !self.can_add() {
            return None;
        }
        let address = self.address.trim();
        let repository = if address.is_empty() {
            RepoToAdd::Github { id: self.chosen.clone()? }
        } else {
            match RepoUrl::try_from(address.to_owned()) {
                Ok(url) => RepoToAdd::Address { url },
                Err(e) => {
                    self.failure = Some(format!("Couldn't add the project: {e}"));
                    return None;
                }
            }
        };
        self.adding = true;
        self.failure = None;
        Some(RepoAddLinked { repository })
    }

    /// The one already there when it was added before, or `None` with [`AddProject::failure`] saying why.
    pub fn added(&mut self, added: Result<Repo, ClientError>) -> Option<Repo> {
        self.adding = false;
        added.map_err(|e| self.failure = Some(refusals::couldnt("add the project", &e))).ok()
    }

    fn first_page(&self) -> Ask {
        Ask { turn: self.turn, request: GithubRepositoryList { search: self.search.trim().to_owned(), after: None } }
    }
}
