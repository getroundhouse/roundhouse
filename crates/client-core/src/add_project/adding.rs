use std::time::Duration;

use protocol::client::github_repositories::{GithubRepositories, GithubRepositoryList};
use protocol::client::records::{AddTo, ProjectAdd, ProjectAddition, RepositoryChoice, RepositoryStep};
use protocol::model::{ClientRequestId, CloneSettings, GithubRepositoryId, ProjectId};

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

/// The search can change while the selected rows stay above it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedRepository {
    pub choice: RepositoryChoice,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct AddProject {
    search: String,
    turn: Turn,
    listed: Listed,
    chosen: Option<GithubRepositoryId>,
    selected: Vec<PickedRepository>,
    steps: Vec<RepositoryStep>,
    request: Option<ProjectAdd>,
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
            selected: vec![],
            steps: vec![],
            request: None,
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
        !self.adding && !self.selected.is_empty()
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

    pub fn selected(&self) -> &[PickedRepository] {
        &self.selected
    }

    pub fn clear_focus(&mut self) {
        self.chosen = None;
    }

    pub fn focus(&mut self, id: GithubRepositoryId) {
        self.chosen = Some(id);
    }

    pub fn toggle(&mut self, row: PickedRepository) {
        if self.adding {
            return;
        }
        self.failure = None;
        self.steps.clear();
        self.chosen = None;
        if let Some(index) = self.selected.iter().position(|r| r.choice == row.choice) {
            self.selected.remove(index);
        } else {
            let at = match row.choice {
                RepositoryChoice::NewLocal { .. } | RepositoryChoice::NewGithub { .. } => 0,
                RepositoryChoice::Folder { .. } | RepositoryChoice::SetUpFolder { .. } => {
                    self.selected.partition_point(|r| !matches!(r.choice, RepositoryChoice::Github { .. }))
                }
                RepositoryChoice::Github { .. } => self.selected.len(),
            };
            self.selected.insert(at, row);
        }
    }

    pub fn replace(&mut self, index: usize, row: PickedRepository) {
        if !self.adding
            && let Some(picked) = self.selected.get_mut(index)
        {
            *picked = row;
            self.failure = None;
            self.steps.clear();
            self.chosen = None;
        }
    }

    pub fn suggested_name(&self) -> &str {
        self.selected.first().and_then(|row| row.name.rsplit('/').next()).unwrap_or_default()
    }

    pub fn add(&mut self, project: AddTo, clones: Option<CloneSettings>) -> Option<ProjectAdd> {
        if self.adding || !self.can_add() && !matches!(&project, AddTo::Edit { remove, .. } if !remove.is_empty()) {
            return None;
        }
        let repositories = self.selected.iter().map(|r| r.choice.clone()).collect::<Vec<_>>();
        let same = self
            .request
            .as_ref()
            .filter(|r| r.project == project && r.repositories == repositories && r.clones == clones);
        let client_request_id = same.map_or_else(crate::new_request_id, |r| r.client_request_id.clone());
        let request = ProjectAdd { client_request_id, project, repositories, clones };
        self.adding = true;
        self.steps.clear();
        self.failure = None;
        self.request = Some(request.clone());
        Some(request)
    }

    pub fn running(&self) -> Option<&ClientRequestId> {
        self.request.as_ref().filter(|_| self.adding).map(|r| &r.client_request_id)
    }

    pub fn step_at(&self, index: usize) -> Option<&RepositoryStep> {
        self.steps.get(index)
    }

    /// Partway through an add, for a picture of it. The app follows how far it has got on the hub.
    #[cfg(any(test, feature = "testing"))]
    pub fn progress(&mut self, progress: ProjectAddition) {
        if self.adding && progress.steps.len() == self.selected.len() {
            self.steps = progress.steps;
        }
    }

    pub fn added(&mut self, reply: Result<ProjectAddition, ClientError>) -> Option<ProjectId> {
        self.adding = false;
        let editing = self.request.as_ref().is_some_and(|r| matches!(r.project, AddTo::Edit { .. }));
        let reply = reply
            .map_err(|e| {
                if !editing || e.would_lose().is_none() {
                    let action = if editing { "change the repositories" } else { "add the project" };
                    self.failure = Some(refusals::couldnt(action, &e));
                }
            })
            .ok()?;
        for (index, choice) in reply.prepared {
            if let Some(row) = self.selected.get_mut(index) {
                row.choice = choice;
            }
        }
        self.steps = reply.steps;
        if reply.added.is_none() {
            let failures = self
                .steps
                .iter()
                .filter_map(|step| if let RepositoryStep::Failed { message } = step { Some(message) } else { None })
                .collect::<Vec<_>>();
            self.failure = Some(match failures.as_slice() {
                [one] => (*one).clone(),
                [] => "Couldn't add the project.".to_owned(),
                _ => format!("Couldn't add {} repositories.", failures.len()),
            });
        }
        reply.added
    }

    fn first_page(&self) -> Ask {
        Ask { turn: self.turn, request: GithubRepositoryList { search: self.search.trim().to_owned(), after: None } }
    }
}
