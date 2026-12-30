use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use github::Leaving;
use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{OwnPullRequest, PullRequestFound, Workspace, WorkspaceId};
use schedule::{Schedule, Went};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use tokio::time::Instant;
use tracing::{Instrument as _, debug};

use super::super::Hub;
use super::own::{WaitsRead, WorkspaceRead, found_on_another_branch};
use super::recording::Found;
use super::schedule;
use super::token_limits::TokenLimits;
use super::unseen::OwnUnread;
use crate::hub::github_observed::{Heard, ReadWent};
use crate::{jobs, spans};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::hub::pull_requests) enum Asked {
    Waiting,
    /// A turn may have pushed, so read at once and recount uncommitted files. Nobody has asked to use the reserve.
    AfterTurn,
    /// No sooner than [`crate::Timers::agent_spacing`] after the last, and leaving the part of GitHub's limit kept for
    /// everything else, so an agent in a loop can't spend the limit the user's own `gh` shares. Never answered with
    /// what was known before, which may be from before the agent pushed.
    Agent,
    /// Leaves the part of GitHub's limit kept for everything else.
    InTurn,
}

impl Asked {
    pub(in crate::hub::pull_requests) fn leaving(self) -> Leaving {
        match self {
            Self::Waiting => Leaving::Nothing,
            Self::AfterTurn | Self::Agent | Self::InTurn => Leaving::ForOthers,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum When {
    Always,
    /// Only while what's known was found on another branch than the one checked out, since a read that began meanwhile
    /// may have found the new one's.
    OnAnotherBranch,
    /// Only while the cache has no read that began within [`crate::Timers::fresh_for_clients`]. Never for a read that
    /// follows something that may have changed it, such as a turn ending.
    UnlessFresh,
}

#[derive(Debug)]
pub(super) enum Answer {
    Read(Option<OwnPullRequest>),
    Known(Option<PullRequestFound>, ApiError),
}

impl Answer {
    /// Fails only when nothing was known.
    pub(super) fn or_known(self) -> Result<Option<OwnPullRequest>, ApiError> {
        match self {
            Self::Read(pull_request) | Self::Known(Some(PullRequestFound { pull_request }), _) => Ok(pull_request),
            Self::Known(None, e) => Err(e),
        }
    }

    /// Only what was read since it was asked.
    pub(super) fn read(self) -> Result<Option<OwnPullRequest>, ApiError> {
        match self {
            Self::Read(pull_request) => Ok(pull_request),
            Self::Known(_, e) => Err(e),
        }
    }
}

pub(in super::super) type ReadsHeld = OwnedMutexGuard<()>;

pub(in super::super) struct Reading {
    /// Held while a workspace's pull request is read, so its answers are recorded in the order they were asked for.
    pub(super) gates: Mutex<HashMap<WorkspaceId, Arc<AsyncMutex<()>>>>,
    pub(super) schedules: Mutex<HashMap<WorkspaceId, Schedule>>,
    pub(super) limits: TokenLimits,
    /// Held while an agent's read and a wait it starts go, so the wait is recorded before another of the workspace's
    /// agents' reads can judge it. Apart from [`Reading::gates`], so they don't wait behind a read whose worker is
    /// slow.
    pub(super) agent_gates: Mutex<HashMap<WorkspaceId, Arc<AsyncMutex<()>>>>,
    pub(super) remote_read_at: Mutex<HashMap<WorkspaceId, Instant>>,
    pub(super) counted: Mutex<HashMap<WorkspaceId, Counted>>,
    #[cfg(test)]
    pub(super) spacing_waiters: std::sync::atomic::AtomicUsize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Counted {
    pub(super) url: String,
    pub(super) files: u32,
}

impl Reading {
    pub(in super::super) fn new() -> Self {
        Self {
            gates: Mutex::new(HashMap::new()),
            schedules: Mutex::new(HashMap::new()),
            limits: TokenLimits::default(),
            agent_gates: Mutex::new(HashMap::new()),
            remote_read_at: Mutex::new(HashMap::new()),
            counted: Mutex::new(HashMap::new()),
            #[cfg(test)]
            spacing_waiters: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    pub(super) fn wait_longer(&self, id: &WorkspaceId) {
        let last = self.schedules.lock().get(id).copied();
        self.wait_longer_than(id, last);
    }

    pub(super) fn wait_longer_than(&self, id: &WorkspaceId, before: Option<Schedule>) {
        let next = Schedule::after(before, Instant::now(), Asked::InTurn, Went::Failed);
        self.schedules.lock().insert(id.clone(), next);
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "the spacing reads of a workspace's pull request that agents ask for keep to"
    )]
    pub(super) async fn space_out(&self, id: &WorkspaceId, spacing: Duration) {
        let last =
            self.schedules.lock().get(id).map(|last| last.read_at).max(self.remote_read_at.lock().get(id).copied());
        if let Some(last) = last {
            #[cfg(test)]
            struct Guard<'a>(&'a std::sync::atomic::AtomicUsize);
            #[cfg(test)]
            impl Drop for Guard<'_> {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
            #[cfg(test)]
            let _guard = {
                self.spacing_waiters.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Guard(&self.spacing_waiters)
            };
            tokio::time::sleep_until(last + spacing).await;
        }
    }
}

impl Hub {
    /// Fails only when nothing is known of it and it can't be read now.
    pub(crate) async fn workspace_pull_request(
        self: &Arc<Self>,
        id: WorkspaceId,
    ) -> Result<Option<OwnPullRequest>, ApiError> {
        self.read_pull_request(&id, Asked::Waiting, When::UnlessFresh).await?.or_known()
    }

    /// Fails rather than say what was known before.
    pub(crate) async fn pull_request_for_agent(
        self: &Arc<Self>,
        id: &WorkspaceId,
    ) -> Result<Option<OwnPullRequest>, ApiError> {
        self.read_pull_request(id, Asked::Agent, When::Always).await?.read()
    }

    /// One read at a time for each workspace, so an older answer can't land after a newer one. Where it can't be read
    /// at all, as with no login, one with nothing known is recorded as none, so the app offers to create one.
    pub(super) async fn read_pull_request(
        self: &Arc<Self>,
        id: &WorkspaceId,
        asked: Asked,
        when: When,
    ) -> Result<Answer, ApiError> {
        let asked_at = Instant::now();
        if asked == Asked::Agent {
            self.pull_requests.space_out(id, self.timers.agent_spacing).await;
        }
        jobs::step("waiting for the workspace's turn to read its pull request");
        let gate = self.pull_requests.gates.lock().entry(id.clone()).or_default().clone();
        let held = gate.lock_owned().await;
        let workspace = self.workspace(id).await?;
        let known = self.known_of(&workspace);
        let last = self.pull_requests.schedules.lock().get(id).copied();
        if let Some(last) = last.filter(|last| last.read_at > asked_at) {
            let answer = match known {
                Some(found) if last.found => Answer::Read(found.pull_request),
                known => Answer::Known(known, couldnt_read()),
            };
            return Ok(answer);
        }
        // What's known is the branch's pull request, found since the worktree checked it out, unless the cache has
        // forgotten it.
        let forgotten = known.is_none() && workspace.pull_request_link.is_some();
        let elsewhere = found_on_another_branch(
            workspace.pull_request_link.as_ref(),
            workspace.pull_request_branch.as_ref(),
            self.branches_of(id).as_ref(),
        );
        if when == When::OnAnotherBranch && !elsewhere && !forgotten {
            return Ok(Answer::Read(known.and_then(|found| found.pull_request)));
        }
        if when == When::UnlessFresh
            && let Some(found) = self.own_from_cache(&workspace).await
        {
            let (_, changed) = self.record(&workspace, &Ok(found.clone())).await?;
            if let Some(workspace) = changed {
                self.notify(HubNotice::Workspace(workspace));
            }
            // Only how many files are uncommitted was read, which what's worked out of it says from now.
            self.github_read_ended(id, ReadWent::Recounted, Heard::Nothing);
            return Ok(Answer::Read(found.read.pull_request));
        }
        let read_at = Instant::now();
        // One whose branch needs nothing of GitHub, such as one pushed nowhere yet, needs no token.
        let asking = self.asking(vec![workspace.clone()]).await;
        let login = self.reading_as(Some(&workspace.project_id));
        let read = match &login {
            _ if !asking.needs_github() => asking.settled(),
            Err(e) => asking.failed(&super::polling::no_login(e)),
            Ok((reads_as, token)) => {
                if self.pull_requests.limits.allows(reads_as, asked, self.now_ms()).is_err() {
                    self.github_read_ended(id, ReadWent::HeldBack, Heard::Nothing);
                    return Ok(Answer::Known(known, limit_used_up()));
                }
                let read = self.read_own(reads_as, token, asking, asked).await;
                self.github_said(reads_as, read.rate_limit);
                read.found
            }
        };
        let read = read.into_iter().next().map_or_else(|| WorkspaceRead::unread(couldnt_read()), |(_, read)| read);
        // However the job this is in goes on, so what's recorded and what's said of it agree.
        let hub = self.clone();
        let reads_as = login.ok().map(|(account, _)| account);
        let taking = Taking { workspace, known, last, read_at, asked, reads_as, _held: held };
        jobs::uncut(async move { hub.take_answer(taking, read).await }).await
    }

    /// Says what changed, its waits first, so no client sees the bar move on while a wait goes on. Whether it found
    /// something new is judged against what was known before it began, since the read keeps what it found in the cache.
    pub(super) async fn take_answer(
        self: Arc<Self>,
        Taking { workspace, known, last, read_at, asked, reads_as, _held }: Taking,
        WorkspaceRead { own: read, waits }: WorkspaceRead,
    ) -> Result<Answer, ApiError> {
        let id = &workspace.id;
        let (recorded, changed) = self.record(&workspace, &read).await?;
        // Pull requests that moved while they were read were read all the same, so that's no sign GitHub can't be.
        let waits_failed = waits.iter().any(|w| w.read.as_ref().is_err_and(|u| u.error.code != ErrorCode::Conflict));
        let went = match &read {
            Ok(_) if waits_failed => Went::Failed,
            // Every read is newer than the last, so it's what it says that's compared.
            Ok(Found { read, .. }) if !known.as_ref().is_some_and(|known| known.says_the_same(read)) => Went::Changed,
            Ok(Found { read, .. }) => Went::Same(read.pull_request.as_ref()),
            Err(unread) => {
                let e = unread.error();
                debug!(
                    name: "pull_requests.unread",
                    workspace_id = %id,
                    code = ?e.code,
                    error = e.message,
                    "The pull request couldn't be read"
                );
                Went::Failed
            }
        };
        let next = Schedule::after(last, read_at, asked, went);
        self.pull_requests.schedules.lock().insert(id.clone(), next);
        for WaitsRead { repository, read } in waits {
            match read {
                Ok(snapshot) => self.observe_remote_follows(id, &snapshot).await,
                Err(unread) => self.remote_follows_failed(id, Some(&repository), unread).await,
            }
        }
        // What's known once it's recorded, which is no longer the none known before where GitHub showed no repository.
        let known = changed.as_ref().map_or(known, |changed| self.known_of(changed));
        if let Some(workspace) = changed {
            self.notify(HubNotice::Workspace(workspace));
        }
        // After the workspace, so whoever's told has it as it's recorded now.
        let heard = self.heard_of_repository(&workspace.project_id, reads_as.as_ref(), &read).await;
        let ended = match &read {
            Ok(_) => ReadWent::Read,
            Err(OwnUnread::NotKnown) => ReadWent::HeldBack,
            Err(OwnUnread::Failed(_) | OwnUnread::Unseen { .. }) => ReadWent::Failed,
        };
        self.github_read_ended(id, ended, heard);
        let answer = match read {
            Ok(Found { read, .. }) => Answer::Read(read.pull_request),
            Err(unread) => Answer::Known(recorded.or(known), unread.error()),
        };
        Ok(answer)
    }

    /// Starts the workspace's schedule of reads from now, for a workspace whose branch was only now taken from its
    /// base, so there's no pull request to find until an agent's turn makes one.
    pub(in super::super) fn nothing_to_read_yet(&self, id: &WorkspaceId) {
        self.pull_requests.schedules.lock().insert(id.clone(), Schedule::starting(Instant::now()));
    }

    pub(crate) fn read_pull_request_after_turn(self: &Arc<Self>, id: &WorkspaceId) {
        self.read_pull_request_soon(id, Asked::AfterTurn, When::Always);
    }

    pub(in super::super) fn read_pull_request_after_move(self: &Arc<Self>, id: &WorkspaceId, when: When) {
        self.read_pull_request_soon(id, Asked::Agent, when);
    }

    /// Reads the workspace's pull request on its own task, so whatever saw the change doesn't wait on GitHub.
    fn read_pull_request_soon(self: &Arc<Self>, id: &WorkspaceId, asked: Asked, when: When) {
        let (hub, id) = (self.clone(), id.clone());
        let span = spans::workspace(&id);
        tokio::spawn(
            async move {
                let read = hub.read_pull_request(&id, asked, when).await;
                if let Err(e) = read.and_then(Answer::or_known) {
                    debug!(
                        name: "pull_requests.reread_failed",
                        workspace_id = %id,
                        error = e.message,
                        "Couldn't read the pull request as it may have changed"
                    );
                }
            }
            .instrument(span),
        );
    }
}

pub(super) struct Taking {
    pub(super) workspace: Workspace,
    pub(super) known: Option<PullRequestFound>,
    pub(super) last: Option<Schedule>,
    pub(super) read_at: Instant,
    pub(super) asked: Asked,
    pub(super) reads_as: Option<super::ReadsAs>,
    pub(super) _held: ReadsHeld,
}

fn limit_used_up() -> ApiError {
    ApiError::new(ErrorCode::Unavailable, "GitHub's hourly limit is used up, so it can't be read until it resets")
}

pub(super) fn couldnt_read() -> ApiError {
    ApiError::new(ErrorCode::Worker, "the pull request couldn't be read")
}
