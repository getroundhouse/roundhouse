use std::collections::HashMap;
use std::sync::Arc;

use github::{BRANCHES_A_QUERY, Unread};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubToken, PrState, PullRequestFound, Workspace, WorkspaceStatus};
use tokio::time::Instant;
use tracing::debug;

use crate::hub::github_observed::{Heard, ReadWent};
use crate::hub::pull_requests::own::WorkspaceRead;
use crate::hub::pull_requests::reading::{ReadsHeld, Taking, couldnt_read};
use crate::hub::pull_requests::remote::{ReadsAs, waited};
use crate::hub::pull_requests::{Asked, Hub, schedule};
use crate::jobs::{self, Ended, JobKind, Limits};
use crate::store::{PollWorkspace, Store};

/// The queries a read of workspaces' pull requests makes at most, for every [`BRANCHES_A_QUERY`] of its workspaces and
/// of the pull requests their waits watch, each given the time the hub gives a call to GitHub: one to ask which pull
/// requests their branches have, then two rounds for most, and as many again for pages and for what's under them in
/// their stacks, read again twice for pull requests that moved as they were read.
const QUERIES_AT_MOST: u32 = 13;

impl Hub {
    pub(crate) async fn watch_pull_requests(self: Arc<Self>) {
        tokio::join!(self.clone().watch_own_pull_requests(), self.watch_followed_references());
    }

    /// Waits on no read, so one that hangs holds up only what's read as its token, and that only until its limit.
    #[expect(clippy::disallowed_methods, reason = "the pace the pull requests nobody asks for are read at")]
    async fn watch_own_pull_requests(self: Arc<Self>) {
        let pace = self.timers.read_pace;
        loop {
            tokio::time::sleep(pace).await;
            self.start_due_own_reads().await;
        }
    }

    pub(in crate::hub) async fn to_read_in_turn(&self) -> Vec<PollWorkspace> {
        let waited = self.blocking(Store::workspaces_with_follows).await.unwrap_or_default();
        let shown = self.followers.workspaces();
        // Detail and agent waits can outlive the directory or cover a workspace it hasn't received yet.
        let ids: Vec<_> = {
            let listed = self.listed_workspaces(WorkspaceStatus::Ready);
            let schedules = self.pull_requests.schedules.lock();
            let now = Instant::now();
            listed
                .iter()
                .map(|row| &row.id)
                .chain(&shown)
                .chain(&waited)
                .filter(|id| {
                    schedules
                        .get(*id)
                        .is_none_or(|schedule| schedule.due_at(waited.contains(*id), shown.contains(*id)) <= now)
                })
                .cloned()
                .collect()
        };
        if ids.is_empty() {
            return Vec::new();
        }
        let Ok(workspaces) = self.blocking(move |store| store.poll_workspaces(&ids)).await else { return Vec::new() };
        // One whose pull request the cache has forgotten, as after it was emptied, is known as none until it's read.
        let listed: Vec<_> = workspaces
            .into_iter()
            .map(|workspace| {
                let state = workspace
                    .pull_request_link
                    .as_ref()
                    .and_then(|linked| linked.link.as_ref())
                    .and_then(|link| self.github_cache.linked_state(link));
                let branches = match state {
                    Some(PrState::Closed | PrState::Merged) => self.branches_of(&workspace.id),
                    Some(PrState::Open | PrState::Unknown) | None => None,
                };
                (workspace, state, branches)
            })
            .collect();
        let due = schedule::due(&listed, &self.pull_requests.schedules.lock(), &waited, &shown, Instant::now());
        due.into_iter().cloned().collect()
    }

    async fn waited_in(&self, workspaces: &[PollWorkspace]) -> usize {
        let waits = self.blocking(Store::remote_follows).await.unwrap_or_default();
        let mut waited = waited(waits.into_iter().map(|wait| self.as_read(wait)).collect());
        let mut theirs = workspaces.iter().filter_map(|workspace| waited.remove(&workspace.id));
        theirs.by_ref().flatten().map(|waited| waited.selection.numbers().len()).sum()
    }

    /// Starts the reads of workspaces' pull requests that are due, but not for a token whose read is under way, or
    /// whose limit is down to the part kept for everything else. A read held back is told as its end, so what's worked
    /// out of it isn't said to be current.
    async fn start_due_own_reads(self: &Arc<Self>) {
        let listed_at = Instant::now();
        let mut by_token: Vec<(ReadsAs, Vec<PollWorkspace>)> = Vec::new();
        for workspace in self.to_read_in_turn().await {
            let Ok((reads_as, _)) = self.reading_as(Some(&workspace.project_id)) else {
                // So it doesn't come up again at once, ahead of the rest.
                self.pull_requests.wait_longer(&workspace.id);
                self.github_read_ended(&workspace.id, ReadWent::HeldBack, Heard::Nothing);
                continue;
            };
            match by_token.iter_mut().find(|(read_as, _)| *read_as == reads_as) {
                Some((_, workspaces)) => workspaces.push(workspace),
                None => by_token.push((reads_as, vec![workspace])),
            }
        }
        let busy = self.own_reads.busy();
        for (reads_as, workspaces) in by_token.into_iter().filter(|(reads_as, _)| !busy.contains(reads_as)) {
            if self.pull_requests.limits.allows(&reads_as, Asked::InTurn, self.now_ms()).is_err() {
                for workspace in &workspaces {
                    self.github_read_ended(&workspace.id, ReadWent::HeldBack, Heard::Nothing);
                }
                continue;
            }
            if !self.own_reads.has_room(JobKind::ReadOwnPullRequests) {
                return;
            }
            self.start_own_read(reads_as, workspaces, listed_at).await;
        }
    }

    /// Starts one read of the workspaces' pull requests. Once it ends, each workspace it didn't finish waits longer for
    /// its next, and says so on its waits.
    async fn start_own_read(self: &Arc<Self>, reads_as: ReadsAs, workspaces: Vec<PollWorkspace>, listed_at: Instant) {
        if workspaces.is_empty() {
            return;
        }
        let looks = workspaces.len().saturating_add(self.waited_in(&workspaces).await);
        let queries = u32::try_from(looks.div_ceil(BRANCHES_A_QUERY)).unwrap_or(u32::MAX);
        let limits = Hub::read_limits(queries.saturating_mul(QUERIES_AT_MOST));
        let before: Vec<_> = {
            let schedules = self.pull_requests.schedules.lock();
            workspaces.iter().map(|workspace| (workspace.id.clone(), schedules.get(&workspace.id).copied())).collect()
        };
        let (hub, token_of) = (self.clone(), reads_as.clone());
        let work = async move { hub.read_own_in_turn(&token_of, workspaces, listed_at).await };
        let hub = self.clone();
        let after = move |ended: Ended| async move {
            if let Some(error) = unfinished(&ended, limits) {
                for (id, before) in before {
                    hub.pull_requests.wait_longer_than(&id, before);
                    hub.remote_follows_failed(&id, None, Unread::whole(error.clone())).await;
                    hub.github_read_ended(&id, ReadWent::Failed, Heard::Nothing);
                }
            }
        };
        if let Err(not) = self.own_reads.start(JobKind::ReadOwnPullRequests, reads_as, limits, work, after) {
            debug!(name: "pull_requests.read_unstarted", ?not, "A read of workspaces' pull requests didn't start");
        }
    }

    /// A project's account may have changed while the batch waited for its turn. Leave those workspaces for
    /// a batch on their new account.
    fn still_read_as(&self, reads_as: &ReadsAs, workspaces: &mut Vec<PollWorkspace>) -> Option<GithubToken> {
        let mut token = None;
        workspaces.retain(|workspace| {
            if let Ok((current, login)) = self.reading_as(Some(&workspace.project_id))
                && &current == reads_as
            {
                token = Some(login);
                return true;
            }
            self.github_read_ended(&workspace.id, ReadWent::HeldBack, Heard::Nothing);
            false
        });
        token
    }

    /// Records what each read found, but for one whose read someone asked for has begun since, which records what it
    /// found.
    async fn read_own_in_turn(
        self: &Arc<Self>,
        reads_as: &ReadsAs,
        mut workspaces: Vec<PollWorkspace>,
        listed_at: Instant,
    ) {
        let token = self.still_read_as(reads_as, &mut workspaces);
        let reading = self.turns_of(workspaces, listed_at).await;
        let read_at = Instant::now();
        let last: HashMap<_, _> = {
            let mut schedules = self.pull_requests.schedules.lock();
            reading
                .iter()
                .map(|(_, workspace, _)| {
                    let last = schedules.insert(workspace.id.clone(), schedule::Schedule::starting(read_at));
                    (workspace.id.clone(), last)
                })
                .collect()
        };
        let asking = self.asking(reading.iter().map(|(_, workspace, _)| workspace.clone()).collect()).await;
        let read = match token.filter(|_| asking.needs_github()) {
            Some(token) => {
                let read = self.read_own(reads_as, &token, asking, Asked::InTurn).await;
                self.github_said(reads_as, read.rate_limit);
                read.found
            }
            None => asking.settled(),
        };
        let reads_as = reads_as.clone();
        let mut found: HashMap<_, _> = read.into_iter().collect();
        let hub = self.clone();
        jobs::uncut(async move {
            for (known, workspace, held) in reading {
                let answer = found.remove(&workspace.id).unwrap_or_else(|| WorkspaceRead::unread(couldnt_read()));
                let last = last.get(&workspace.id).copied().flatten();
                let taking = Taking {
                    workspace,
                    known,
                    last,
                    read_at,
                    asked: Asked::InTurn,
                    reads_as: Some(reads_as.clone()),
                    _held: held,
                };
                if let Err(e) = hub.clone().take_answer(taking, answer).await {
                    debug!(
                        name: "pull_requests.unrecorded",
                        error = e.message,
                        "Couldn't record a workspace's pull request read in turn"
                    );
                }
            }
        })
        .await;
    }

    async fn turns_of(
        &self,
        workspaces: Vec<PollWorkspace>,
        listed_at: Instant,
    ) -> Vec<(Option<PullRequestFound>, Workspace, ReadsHeld)> {
        let mut reading = Vec::new();
        for listed in workspaces {
            let gate = self.pull_requests.gates.lock().entry(listed.id.clone()).or_default().clone();
            let Ok(held) = gate.try_lock_owned() else { continue };
            let schedule = self.pull_requests.schedules.lock().get(&listed.id).copied();
            if schedule.is_some_and(|schedule| schedule.read_at > listed_at) {
                continue;
            }
            match self.workspace(&listed.id).await {
                Ok(workspace)
                    if schedule::read_in_turn(workspace.status) && workspace.project_id == listed.project_id =>
                {
                    reading.push((self.known_of(&workspace), workspace, held));
                }
                Ok(_) => {}
                Err(e) => {
                    debug!(
                        name: "pull_requests.workspace_unread",
                        workspace_id = %listed.id,
                        error = e.message,
                        "Couldn't read a workspace's record to read its pull request"
                    );
                }
            }
        }
        reading
    }
}

/// Asking again won't help until someone logs in, so one with nothing known is recorded as none, and the app offers to
/// create one. A read of waits takes it as one that may work later, so the waits go on waiting.
pub(in crate::hub::pull_requests) fn no_login(error: &ApiError) -> ApiError {
    ApiError::new(ErrorCode::Unavailable, error.message.clone())
}

/// `None` for a read that finished, or got as far as recording. Agents read it, so it says what happened in their
/// terms.
fn unfinished(ended: &Ended, limits: Limits) -> Option<ApiError> {
    if ended.finished_or_ran_uncut() {
        return None;
    }
    let message = if let Ended::Panicked { .. } = ended {
        "reading the pull requests failed in the hub".to_string()
    } else {
        format!("reading the pull requests took longer than {} s, so it was stopped", limits.work.as_secs())
    };
    Some(ApiError::new(ErrorCode::Worker, message))
}
