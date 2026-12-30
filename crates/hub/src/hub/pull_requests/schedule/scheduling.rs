use std::collections::{HashMap, HashSet};
use std::time::Duration;

use protocol::model::{Branches, MergeState, OwnPullRequest, PrState, WorkspaceId, WorkspaceStatus};
use tokio::time::Instant;

use super::super::Asked;
use super::super::own::found_on_another_branch;
use crate::store::PollWorkspace;

/// Soon enough to see a check finish or the merge queue merge it within a couple of minutes.
pub(super) const SOONEST: Duration = Duration::from_mins(2);

/// How often one a client shows in full, as the pull request's bar does, is read while it's open, however long it has
/// come back the same, so what's on screen is no staler than this. *Unconfirmed.*
pub(super) const SHOWN: Duration = Duration::from_secs(30);

/// A turn there, or showing it, reads it at once anyway.
pub(super) const LATEST: Duration = Duration::from_mins(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) struct Schedule {
    pub(in super::super) read_at: Instant,
    pub(in super::super) found: bool,
    pub(in super::super) every: Duration,
}

impl Schedule {
    pub(in super::super) fn starting(now: Instant) -> Self {
        Self { read_at: now, found: false, every: SOONEST }
    }

    /// Back to the soonest when it changed, someone was waiting on it, or it's still moving on GitHub, and otherwise
    /// double the last interval, up to the latest. So is one that failed, since otherwise every workspace would be
    /// tried at the soonest while GitHub can't be reached.
    pub(in super::super) fn after(last: Option<Self>, read_at: Instant, asked: Asked, went: Went) -> Self {
        let every = match went {
            Went::Changed => SOONEST,
            Went::Same(found) if asked != Asked::InTurn || found.is_some_and(moving) => SOONEST,
            Went::Same(_) | Went::Failed => last.map_or(SOONEST * 2, |last| (last.every * 2).min(LATEST)),
        };
        Self { read_at, found: !matches!(went, Went::Failed), every }
    }

    pub(in super::super) fn due_at(self, waited: bool, shown: bool) -> Instant {
        let due = if waited { self.due_at_soonest() } else { self.read_at + self.every };
        if shown { due.min(self.read_at + SHOWN) } else { due }
    }

    /// At the soonest however long it has come back the same, but one that failed waits longer each time, as any does.
    pub(in super::super) fn due_at_soonest(self) -> Instant {
        self.read_at + if self.found { SOONEST } else { self.every }
    }
}

pub(in crate::hub) fn read_in_turn(status: WorkspaceStatus) -> bool {
    status == WorkspaceStatus::Ready
}

#[derive(Clone, Copy, Debug)]
pub(in super::super) enum Went<'a> {
    Changed,
    Same(Option<&'a OwnPullRequest>),
    /// Showing it reads it at once anyway.
    Failed,
}

fn moving(own: &OwnPullRequest) -> bool {
    let (pr, said) = (&own.pull_request, own.pull_request.said());
    said.state == PrState::Open
        && (pr.checks_said().is_some_and(|checks| checks.counts().pending > 0)
            || said.queue.is_some()
            || said.merge_state == MergeState::Computing)
}

/// Each beside its pull request's state, `None` where the hub knows none. One not read since the hub started comes
/// first, open ones first, then whichever has been due longest. A merged or closed one is left unless it was found on
/// another branch than the one checked out. One an agent waits on is due at the soonest even when last read as done,
/// and one a client shows in full every [`SHOWN`] while it's not done.
pub(in super::super) fn due<'a>(
    listed: &'a [(PollWorkspace, Option<PrState>, Option<Branches>)],
    schedules: &HashMap<WorkspaceId, Schedule>,
    waited: &HashSet<WorkspaceId>,
    shown: &HashSet<WorkspaceId>,
    now: Instant,
) -> Vec<&'a PollWorkspace> {
    let done = |w: &PollWorkspace, state: Option<PrState>, branches: Option<&Branches>| {
        matches!(state, Some(PrState::Merged | PrState::Closed))
            && !found_on_another_branch(w.pull_request_link.as_ref(), w.pull_request_branch.as_ref(), branches)
            && !waited.contains(&w.id)
    };
    let mut due: Vec<_> = listed
        .iter()
        .filter(|(w, state, branches)| read_in_turn(w.status) && !done(w, *state, branches.as_ref()))
        .map(|(w, state, _)| {
            (
                w,
                *state,
                schedules.get(&w.id).map(|schedule| schedule.due_at(waited.contains(&w.id), shown.contains(&w.id))),
            )
        })
        .filter(|(_, _, due_at)| due_at.is_none_or(|due_at| due_at <= now))
        .collect();
    due.sort_by_key(|(_, state, due_at)| (due_at.is_some(), *state != Some(PrState::Open), *due_at));
    due.into_iter().map(|(w, _, _)| w).collect()
}
