//! A problem returning after it clears is news. An early warning is given only once per revision.

use protocol::model::{
    FailedCheck, FollowNews, FollowUntil, MergeState, Mergeability, PrState, PullRequest, QueueRemovalReason,
    QueueState,
};

use crate::store::{ToldOf, ToldProblem};

/// Those of `row`'s problems that `told` hasn't told, which it now has.
pub(super) fn newly_told(told: &mut ToldOf, row: &PullRequest, until: FollowUntil) -> Vec<FollowNews> {
    let reopened = row.said().state == PrState::Open && told.previous(&ToldProblem::Closed).is_some();
    let present = present(row, until);
    // The queue takes out one it says it can't merge, which GitHub dates once it has, maybe a read or more later. That
    // exit is what was told, so the queue giving up stays told until GitHub dates it, or it's queued again.
    let unmergeable_told = told.previous(&ToldProblem::Unmergeable).is_some();
    let exit_dated = (present.iter())
        .any(|(now, _)| matches!(now, ToldProblem::LeftQueue { .. }) && is_new(told.previous(now), now));
    told.problems
        .retain(|kept| present.iter().any(|(now, _)| now.same_key(kept)) || !read_clear(kept, row, exit_dated));
    let mut news = Vec::new();
    if reopened {
        news.push(FollowNews::Reopened { pull_request: row.number });
    }
    for (problem, said) in present {
        if !is_new(told.previous(&problem), &problem) {
            continue;
        }
        // When both arrive together, only the dated removal can say why.
        let exit_told = (unmergeable_told && matches!(problem, ToldProblem::LeftQueue { .. }))
            || (exit_dated && problem == ToldProblem::Unmergeable);
        told.keep(problem);
        if !exit_told {
            news.push(said);
        }
    }
    news
}

/// Each problem the pull request has, keyed, with how it's told. A queue owns one it's merging, but for saying it
/// can't, and for what GitHub dates, which is kept whatever the queue says, so a follow started while it's queued
/// knows those from before.
fn present(row: &PullRequest, until: FollowUntil) -> Vec<(ToldProblem, FollowNews)> {
    let (pr, pull_request) = (row.said(), row.number);
    let mut found = Vec::new();
    if pr.state == PrState::Closed {
        return vec![(ToldProblem::Closed, FollowNews::PullRequestClosed { pull_request })];
    }
    if pr.state != PrState::Open {
        return found;
    }
    if pr.queue == Some(QueueState::Unmergeable) {
        found.push((
            ToldProblem::Unmergeable,
            FollowNews::LeftQueue { pull_request, reason: Some(QueueRemovalReason::Unknown) },
        ));
    }
    let history = row.history_said();
    if let Some(left) = history.and_then(|history| history.left_queue.as_ref()) {
        found.push((
            ToldProblem::LeftQueue { at_ms: left.at_ms },
            FollowNews::LeftQueue { pull_request, reason: Some(QueueRemovalReason::of(left)) },
        ));
    }
    if let Some(at_ms) = history.and_then(|history| history.changes_requested_at_ms) {
        found.push((ToldProblem::ChangesRequested { at_ms }, FollowNews::ChangesRequested { pull_request }));
    }
    if row.queued() {
        return found;
    }
    let head = || pr.head.clone();
    if pr.merge_state == MergeState::Dirty || pr.mergeable == Mergeability::Conflicting {
        found.push((ToldProblem::Conflicts { head: head() }, FollowNews::Conflicts { pull_request }));
    }
    if row.linear() == Some(false) || pr.merge_state == MergeState::Behind {
        found.push((ToldProblem::NeedsRebase { head: head() }, FollowNews::NeedsRebase { pull_request }));
    }
    if until == FollowUntil::Merged && pr.is_draft {
        found.push((ToldProblem::Draft, FollowNews::Draft { pull_request }));
    }
    found.extend(check_failure(row, until));
    found
}

/// A required job can wait for all its dependencies before reporting that one failed.
fn check_failure(row: &PullRequest, until: FollowUntil) -> Option<(ToldProblem, FollowNews)> {
    let observed = row.checks_said()?;
    let check_revision = observed.revision.clone();
    let mut failed = until.failed_checks(row);
    let early = failed.is_empty();
    let problem = if early {
        if !matches!(until, FollowUntil::RequiredChecks | FollowUntil::Merged) || !observed.required_pending() {
            return None;
        }
        failed.extend(observed.failed_jobs());
        if failed.is_empty() {
            return None;
        }
        ToldProblem::EarlyCheckFailure { revision: check_revision.clone()? }
    } else {
        // The head can stand in for a missing revision for deduplication only.
        ToldProblem::ChecksFailed { revision: check_revision.clone().unwrap_or_else(|| row.said().head.clone()) }
    };
    let checks = failed
        .into_iter()
        .map(|check| FailedCheck {
            name: check.name.clone(),
            source: check.source.clone(),
            required: observed.requirements_known.then_some(check.required),
        })
        .collect();
    Some((problem, FollowNews::CheckFailure { pull_request: row.number, checks, check_revision, until, early }))
}

/// Told already only of the same key. One GitHub dates is new once it's later.
fn is_new(told: Option<&ToldProblem>, now: &ToldProblem) -> bool {
    match (told, now) {
        (None, _) => true,
        (Some(ToldProblem::ChangesRequested { at_ms: was }), ToldProblem::ChangesRequested { at_ms })
        | (Some(ToldProblem::LeftQueue { at_ms: was }), ToldProblem::LeftQueue { at_ms }) => at_ms > was,
        (Some(was), now) => was != now,
    }
}

/// Whether a read without `told` among its problems shows it clear, which only one that says so does: not one that
/// didn't read its facet, nor one while GitHub works out whether it merges, nor one while the queue has it, which none
/// but the queue giving up is judged on. One GitHub dates is never forgotten, since a later one is new anyway, nor one
/// a newer hub told. The queue giving up is clear once the read has the exit it `exit_dated`, or the pull request is
/// queued again.
fn read_clear(told: &ToldProblem, row: &PullRequest, exit_dated: bool) -> bool {
    let (pr, judged) = (row.said(), !row.queued());
    let merging_known = !matches!(pr.merge_state, MergeState::Computing | MergeState::Unknown);
    match told {
        ToldProblem::ChecksFailed { .. } => judged && row.checks.is_some(),
        ToldProblem::Conflicts { .. } => judged && merging_known && pr.mergeable == Mergeability::Mergeable,
        ToldProblem::NeedsRebase { .. } => judged && merging_known && row.linear() == Some(true),
        ToldProblem::Closed => matches!(pr.state, PrState::Open | PrState::Merged),
        ToldProblem::Draft => judged,
        ToldProblem::Unmergeable => exit_dated || row.queued(),
        ToldProblem::Unavailable => true,
        ToldProblem::EarlyCheckFailure { .. }
        | ToldProblem::ChangesRequested { .. }
        | ToldProblem::LeftQueue { .. }
        | ToldProblem::Unknown => false,
    }
}
