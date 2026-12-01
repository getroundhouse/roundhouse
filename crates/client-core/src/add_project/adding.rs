//! Add project's dialog, as every client holds it: what's searched and listed, what's picked or typed, and adding it.

use std::time::Duration;

use protocol::client::github_repositories::{GithubRepositories, GithubRepositoryList};
use protocol::client::records::{RepoAddLinked, RepoToAdd};
use protocol::model::{GithubRepositoryId, Repo, RepoUrl};

use super::Listed;
use crate::{ClientError, refusals};

/// How long typing in the search has to pause before the hub is asked, so a search typed quickly asks once, and not
/// for every key. *Unconfirmed.*
pub const SEARCH_PAUSE: Duration = Duration::from_millis(250);

/// Which search an ask was for, so a reply to one typed over since is dropped. Each search typed has a turn of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn(u64);

/// A search typed, which is asked of the hub once typing has paused for `wait` and [`AddProject::pause_ended`] is told
/// of `turn`, unless more has been typed by then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause {
    pub turn: Turn,
    pub wait: Duration,
}

/// A page of the repositories to ask the hub for, whose reply goes to [`AddProject::read`] with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub turn: Turn,
    pub request: GithubRepositoryList,
}

/// Add project's dialog: the search, the list of what the hub's GitHub accounts can see, the repository picked from it,
/// the address typed, and adding one of them. Typing an address adds that rather than what's picked, and picking one
/// empties the address.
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
    /// The dialog as it opens, on a hub with GitHub accounts connected or not, as
    /// [`accounts_connected`](super::accounts_connected) says, and the first page of every repository to ask for, with
    /// an account to list them as.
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

    /// The repository picked from the list, unless an address has been typed since.
    pub fn chosen(&self) -> Option<&GithubRepositoryId> {
        self.chosen.as_ref()
    }

    /// Whether adding is under way, while which nothing else is added.
    pub fn adding(&self) -> bool {
        self.adding
    }

    /// Why the last thing done didn't work, in words for a person: why adding failed, until something else is picked
    /// or typed, or else why the list's next page couldn't be read, until the list is replaced.
    pub fn failure(&self) -> Option<&str> {
        let more_failed = match &self.listed {
            Listed::Read { more_failed, .. } => more_failed.as_deref(),
            Listed::NoAccount | Listed::Reading | Listed::Failed(_) => None,
        };
        self.failure.as_deref().or(more_failed)
    }

    /// Whether there's something to add, an address typed or a repository picked, and nothing being added.
    pub fn can_add(&self) -> bool {
        !self.adding && (!self.address.trim().is_empty() || self.chosen.is_some())
    }

    /// Takes the search as it's typed now. Returns the pause to wait before asking for it, or `None` when it's the
    /// search already asked for.
    pub fn search_typed(&mut self, search: &str) -> Option<Pause> {
        if search == self.search {
            return None;
        }
        search.clone_into(&mut self.search);
        self.turn = Turn(self.turn.0 + 1);
        Some(Pause { turn: self.turn, wait: SEARCH_PAUSE })
    }

    /// The first page for what's searched now, once typing has paused for `turn`'s search. `None` when more has been
    /// typed since, which has its own pause, or with no account to list as.
    pub fn pause_ended(&mut self, turn: Turn) -> Option<Ask> {
        (turn == self.turn && self.listed != Listed::NoAccount).then(|| self.first_page())
    }

    /// Asks for every repository again, once the hub couldn't list them.
    pub fn try_again(&mut self) -> Option<Ask> {
        matches!(self.listed, Listed::Failed(_)).then(|| {
            self.listed = Listed::Reading;
            self.first_page()
        })
    }

    /// The next page, as the list is scrolled to its end, when the hub has more and it isn't on its way already. `None`
    /// while the list shows an earlier search than the one typed, whose pages it would add to the wrong list.
    pub fn more(&mut self) -> Option<Ask> {
        let Listed::Read { turn, after: Some(after), reading_more, .. } = &mut self.listed else { return None };
        if *reading_more || *turn != self.turn {
            return None;
        }
        *reading_more = true;
        let request = GithubRepositoryList { search: self.search.trim().to_owned(), after: Some(after.clone()) };
        Some(Ask { turn: self.turn, request })
    }

    /// Takes what the hub said to `ask`, unless a search typed since makes it out of date. A first page replaces what
    /// was listed, keeping what was picked only if it's still there, and a later one adds to it.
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

    /// Takes a later page, or, when it failed, says why and asks for no more, so scrolling to the end doesn't ask again
    /// and again.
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

    /// Picks the repository `id` from the list, in place of any address typed, which the view empties.
    pub fn choose(&mut self, id: GithubRepositoryId) {
        self.chosen = Some(id);
        self.address.clear();
        self.failure = None;
    }

    /// Takes the address as it's typed now, which is added rather than what was picked, once there's one.
    pub fn address_typed(&mut self, address: &str) {
        address.clone_into(&mut self.address);
        if !address.trim().is_empty() {
            self.chosen = None;
            self.failure = None;
        }
    }

    /// What to ask the hub to add: the address typed, or else the repository picked. `None` while one is being added,
    /// with nothing to add, or for an address that can't be one, which [`AddProject::failure`] then says why.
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

    /// Takes what the hub said to adding. Returns the project, which is the one already there when it was added before,
    /// for the view to close the dialog and show it, or `None` with [`AddProject::failure`] saying why it wasn't added.
    pub fn added(&mut self, added: Result<Repo, ClientError>) -> Option<Repo> {
        self.adding = false;
        added.map_err(|e| self.failure = Some(refusals::couldnt("add the project", &e))).ok()
    }

    /// The first page for what's searched now.
    fn first_page(&self) -> Ask {
        Ask { turn: self.turn, request: GithubRepositoryList { search: self.search.trim().to_owned(), after: None } }
    }
}
