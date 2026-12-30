//! A follow can keep reporting events after a problem until its condition or deadline ends it.

use protocol::client::ErrorCode;
use protocol::model::{
    BranchName, Follow, FollowEnd, FollowEnded, FollowNews, FollowOf, FollowUntil, PrState, PullRequestFollow,
    PullRequestNumber, PullRequestsSnapshot,
};

use super::outcomes::{GroupProgress, keep_read, rescoped};
use super::told_problems::newly_told;
use crate::store::{StackPlace, Told, ToldProblem};

/// What it makes of a read: the news to tell, each once, then its end if the read ends it.
pub(in crate::hub::follows) fn follow_on(
    follow: &mut Follow,
    told: &mut Told,
    snapshot: &PullRequestsSnapshot,
    at_ms: i64,
) -> Vec<FollowNews> {
    if let Some(timed_out) = expired(follow, at_ms) {
        return vec![timed_out];
    }
    let Some(scoped) = rescoped(follow, snapshot) else { return Vec::new() };
    let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &mut follow.of else {
        return Vec::new();
    };
    keep_read(watch, scoped, snapshot, at_ms);
    told.pull_requests.retain(|of| watch.snapshot.get(of.number).is_some());
    let mut news = restacked(follow, told, snapshot);
    news.extend(judged(follow, told, at_ms));
    news
}

/// Knowing what its pull requests have as it starts, which [`already`] says, so none of it is told as news. It may end
/// at once.
pub(in crate::hub::follows) fn start(
    follow: &mut Follow,
    told: &mut Told,
    snapshot: &PullRequestsSnapshot,
    at_ms: i64,
) {
    // The receipt carries the initial observation, so only later reads enqueue prompts.
    follow_on(follow, told, snapshot, at_ms);
}

/// The problems its pull requests have as it last read them, which its start knows without telling.
pub(in crate::hub::follows) fn already(follow: &Follow) -> Vec<FollowNews> {
    if follow.ended.is_some() {
        return Vec::new();
    }
    let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), until, .. }) = &follow.of else {
        return Vec::new();
    };
    let mut told = Told::default();
    let rows = watch.snapshot.pull_requests.iter();
    rows.flat_map(|row| newly_told(told.of_mut(row.number), row, *until)).collect()
}

/// Ends it if its deadline has come, with the news that tells.
pub(in crate::hub::follows) fn expired(follow: &mut Follow, at_ms: i64) -> Option<FollowNews> {
    let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &follow.of else { return None };
    let deadline = watch.deadline_at_ms?;
    if follow.ended.is_some() || deadline > at_ms {
        return None;
    }
    end(follow, FollowEnd::TimedOut, at_ms)
}

/// What it makes of a read that failed with `code`, about pull request `about`, on `ours` of its pull requests, or all
/// of them when that's empty. One that says a pull request is gone ends it. One that may pass is told once, until a
/// read works again.
pub(in crate::hub::follows) fn unread(
    follow: &mut Follow,
    told: &mut Told,
    code: ErrorCode,
    about: Option<PullRequestNumber>,
    ours: &[PullRequestNumber],
    at_ms: i64,
) -> Vec<FollowNews> {
    let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &mut follow.of else {
        return Vec::new();
    };
    if let (ErrorCode::NotFound, Some(gone)) = (code, about.filter(|about| ours.contains(about))) {
        watch.affected = vec![gone];
        return end(follow, FollowEnd::NoPullRequest, at_ms).into_iter().collect();
    }
    if !matches!(code, ErrorCode::Unavailable | ErrorCode::Unsupported | ErrorCode::NotFound) {
        return Vec::new();
    }
    let numbers = if ours.is_empty() { watch.numbers() } else { ours.to_vec() };
    let mut newly = Vec::new();
    for number in numbers {
        let of = told.of_mut(number);
        if of.previous(&ToldProblem::Unavailable).is_none() {
            of.keep(ToldProblem::Unavailable);
            newly.push(number);
        }
    }
    match (ours.is_empty(), newly.is_empty()) {
        (_, true) => Vec::new(),
        (true, false) => vec![FollowNews::Unavailable { pull_request: None }],
        (false, false) => {
            newly.into_iter().map(|number| FollowNews::Unavailable { pull_request: Some(number) }).collect()
        }
    }
}

/// Each pull request whose place in its stack has changed since it was told, which the follow's scope already takes in.
/// One whose place it hasn't told yet is kept without telling. Each place is of those under it still open now, so one
/// merging below is no change.
fn restacked(follow: &Follow, told: &mut Told, snapshot: &PullRequestsSnapshot) -> Vec<FollowNews> {
    let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &follow.of else { return Vec::new() };
    let merged = |number| snapshot.get(number).is_some_and(|row| row.said().state == PrState::Merged);
    let mut news = Vec::new();
    for row in &watch.snapshot.pull_requests {
        let Some(stack) = row.stack_said().filter(|_| row.said().state == PrState::Open) else { continue };
        let placed = open_under(&stack.destination, &stack.dependencies, merged);
        let of = told.of_mut(row.number);
        if of.placed.as_ref().is_some_and(|was| open_under(&was.destination, &was.dependencies, merged) != placed) {
            news.push(FollowNews::StackChanged { pull_request: row.number });
        }
        of.placed = Some(placed);
    }
    news
}

fn open_under(
    destination: &BranchName,
    dependencies: &[PullRequestNumber],
    merged: impl Fn(PullRequestNumber) -> bool,
) -> StackPlace {
    let dependencies = dependencies.iter().copied().filter(|number| !merged(*number)).collect();
    StackPlace { destination: destination.clone(), dependencies }
}

/// Tell problems before the final result. That result already names every closure on the last read.
fn judged(follow: &mut Follow, told: &mut Told, at_ms: i64) -> Vec<FollowNews> {
    let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), until, .. }) = &mut follow.of else {
        return Vec::new();
    };
    let progress = GroupProgress::of(watch, *until);
    let mut news = Vec::new();
    for row in &watch.snapshot.pull_requests {
        if matches!(progress, GroupProgress::Waiting) || row.said().state == PrState::Open {
            news.extend(newly_told(told.of_mut(row.number), row, *until));
        }
    }
    let how = match progress {
        GroupProgress::Waiting => return news,
        GroupProgress::Satisfied if *until == FollowUntil::Merged => FollowEnd::Merged,
        GroupProgress::Satisfied => FollowEnd::ChecksPassed,
        GroupProgress::PartiallyCompleted(closed) => {
            watch.affected = closed;
            FollowEnd::PartiallyCompleted
        }
        GroupProgress::Closed(closed) => {
            watch.affected = closed;
            FollowEnd::Closed
        }
    };
    news.extend(end(follow, how, at_ms));
    news
}

/// Ends it `how`, with the news that tells.
fn end(follow: &mut Follow, how: FollowEnd, at_ms: i64) -> Option<FollowNews> {
    follow.ended = Some(FollowEnded { at_ms, how });
    FollowNews::of_end(follow)
}
