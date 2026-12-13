//! A follow's line while it's open.

use protocol::model::{FollowUntil, PullRequest, PullRequestFollow, PullRequestNumber, WaitRead};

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
        .then(|| failed(follow.until, pull_requests).or_else(|| waits::progress(follow.until, pull_requests)))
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

/// The checks it goes by that failed, which are those the hub tells of. Each pull request's are named after its number
/// where there are several.
fn failed(until: FollowUntil, pull_requests: &[PullRequest]) -> Option<String> {
    let each: Vec<(PullRequestNumber, String)> = pull_requests
        .iter()
        .filter_map(|pr| {
            let failed = until.failed_checks(pr);
            (!failed.is_empty()).then(|| (pr.number, format!("{} failed", failed.join(", "))))
        })
        .collect();
    match each.as_slice() {
        [] => None,
        [(_, failed)] if pull_requests.len() == 1 => Some(failed.clone()),
        several => {
            let named: Vec<String> =
                several.iter().map(|(number, failed)| format!("#{}: {failed}", number.get())).collect();
            Some(named.join(&format!(" {APART}")))
        }
    }
}
