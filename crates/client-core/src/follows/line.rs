//! A follow's line while it's open.

use protocol::model::{FollowUntil, PullRequestFollow, PullRequestNumber, PullRequestProgress, WaitRead};

use super::APART;
use crate::waits;

/// What its line says after what it follows: the checks that failed while they stand, since it follows on past them,
/// or else how far it has got, as a wait's line says. Until there's a reading to say either from, what it follows
/// until.
pub fn stands(follow: &PullRequestFollow, read: Option<&WaitRead>) -> String {
    let Some(read) = read else { return until(follow.until).to_string() };
    if read.read_error.is_some() {
        return "couldn't refresh GitHub".to_string();
    }
    // An update can empty what an older hub kept of it, leaving nothing to say until it's read again.
    let pull_requests = &read.pull_requests;
    (!pull_requests.is_empty())
        .then(|| failed(follow.until, read).or_else(|| waits::progress(follow.until, pull_requests)))
        .flatten()
        .unwrap_or_else(|| until(follow.until).to_string())
}

fn until(until: FollowUntil) -> &'static str {
    match until {
        FollowUntil::RequiredChecks => "until required checks pass",
        FollowUntil::AllChecks | FollowUntil::Checks => "until checks pass",
        FollowUntil::Merged | FollowUntil::Done | FollowUntil::Unknown => "until merged",
    }
}

/// Prefer a failure, then a PR still waiting for its goal. A stale read can only name the requested PRs.
pub fn preview(follow: &PullRequestFollow, read: Option<&WaitRead>) -> Option<(PullRequestNumber, Option<String>)> {
    let requested = follow.followed();
    if let Some(read) = read.filter(|read| read.read_error.is_none()) {
        if let Some((number, text)) = failures(follow.until, read).next() {
            return Some((number, Some(text)));
        }
        let waiting = read.pull_requests.iter().filter(|pr| follow.until.progress(pr) == PullRequestProgress::Waiting);
        if let Some(row) = waiting.min_by_key(|pr| !requested.contains(&pr.number)) {
            return Some((row.number, None));
        }
    }
    Some((*requested.first()?, None))
}

fn failures(until: FollowUntil, read: &WaitRead) -> impl Iterator<Item = (PullRequestNumber, String)> {
    read.pull_requests.iter().filter_map(move |pr| {
        let failed: Vec<_> = until.failed_checks(pr).iter().map(|check| check.name.as_str()).collect();
        (!failed.is_empty()).then(|| (pr.number, format!("{} failed", failed.join(", "))))
    })
}

fn failed(until: FollowUntil, read: &WaitRead) -> Option<String> {
    let mut each = failures(until, read);
    if read.pull_requests.len() == 1 {
        return each.next().map(|(_, text)| text);
    }
    let named: Vec<_> = each.map(|(number, text)| format!("#{}: {text}", number.get())).collect();
    (!named.is_empty()).then(|| named.join(&format!(" {APART}")))
}
