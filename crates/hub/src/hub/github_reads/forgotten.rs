//! Reads of pull requests the cache forgot, only into the cache, recording nothing, so an archived workspace's record
//! keeps its link whatever's read.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use github::{Leaving, PullRequestsAsk};
use parking_lot::Mutex;
use protocol::client::ApiError;
use protocol::model::{
    ProjectId, PullRequestLink, PullRequestNumber, PullRequestSelection, Workspace, WorkspaceStatus,
};

use super::super::{Followed, Hub};
use crate::github_cache::Item;
use crate::hub::pull_requests::ReadsAs;

/// When each pull request the cache forgot was last tried, so one that couldn't be read, or that GitHub no longer has,
/// is tried less often each time, however many show it.
#[derive(Default)]
pub(crate) struct Forgotten(Mutex<HashMap<(ReadsAs, Item), Tried>>);

#[derive(Clone, Copy)]
struct Tried {
    at: Instant,
    wait: Duration,
}

/// How many times [`crate::Timers::read_forgotten_again`] the longest wait between tries is: half an hour, as the
/// longest between reads in turn is.
const LONGEST: u32 = 30;

impl Forgotten {
    /// One not tried for twice the longest wait is forgotten, as one that has been read is.
    pub(super) fn due(
        &self,
        account: &ReadsAs,
        links: Vec<PullRequestLink>,
        again: Duration,
        now: Instant,
    ) -> Vec<PullRequestLink> {
        let longest = again.saturating_mul(LONGEST);
        let mut tried = self.0.lock();
        tried.retain(|_, tried| now.duration_since(tried.at) < longest.saturating_mul(2));
        (links.into_iter())
            .filter(|link| {
                let item = (account.clone(), Item::new(&link.repository, link.number));
                let wait = match tried.get(&item) {
                    None => again,
                    Some(last) if now.duration_since(last.at) >= last.wait => last.wait.saturating_mul(2).min(longest),
                    Some(_) => return false,
                };
                tried.insert(item, Tried { at: now, wait });
                true
            })
            .collect()
    }
}

impl Hub {
    pub(crate) fn forgotten_link(&self, workspace: &Workspace) -> Option<PullRequestLink> {
        if workspace.status != WorkspaceStatus::Archived {
            return None;
        }
        let known = self.known_of(workspace).and_then(|found| found.pull_request);
        let whole = known.is_some_and(|own| {
            let pull_request = own.pull_request;
            pull_request.history.is_some() && pull_request.stack.is_some() && pull_request.checks.is_some()
        });
        workspace.pull_request_linked().filter(|_| !whole).cloned()
    }

    fn read_forgotten(self: &Arc<Self>, project: ProjectId, links: Vec<PullRequestLink>) {
        let hub = self.clone();
        tokio::spawn(async move {
            if let Err(error) = hub.read_forgotten_now(&project, links).await {
                tracing::debug!(
                    name: "github.forgotten_unread",
                    error = error.message,
                    "Couldn't read pull requests the cache had forgotten"
                );
            }
        });
    }

    /// Every archived workspace's, since a client that follows the hub draws each with its pull request, and the list
    /// of who follows what doesn't say which it lists.
    pub(super) async fn read_forgotten_followed(self: &Arc<Self>) {
        if !self.followers.follows(&Followed::Hub) {
            return;
        }
        let Ok(workspaces) = self.workspace_list(true).await else { return };
        let mut projects = HashMap::<_, Vec<_>>::new();
        for workspace in workspaces {
            if let Some(link) = self.forgotten_link(&workspace) {
                projects.entry(workspace.project_id).or_default().push(link);
            }
        }
        for (project, links) in projects {
            self.read_forgotten(project, links);
        }
    }

    async fn read_forgotten_now(&self, project: &ProjectId, links: Vec<PullRequestLink>) -> Result<(), ApiError> {
        let (reads_as, token) = self.reading_as(Some(project))?;
        let links = self.github_forgotten.due(&reads_as, links, self.timers.read_forgotten_again, Instant::now());
        if links.is_empty() {
            return Ok(());
        }
        self.may_read_unasked(&reads_as)?;
        let asks = (links.iter())
            .filter_map(|link| {
                let number = PullRequestNumber::try_from(link.number.get()).ok()?;
                let selection = PullRequestSelection::from(number);
                Some(PullRequestsAsk { repository: link.repository.clone(), selection, known_rules: Vec::new() })
            })
            .collect();
        let read = self.read_pull_requests(&reads_as, &token, asks, Leaving::ForOthers).await;
        self.github_said(&reads_as, read.rate_limit);
        Ok(())
    }
}
