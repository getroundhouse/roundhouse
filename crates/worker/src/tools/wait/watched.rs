//! What a wait on explicit pull requests says, as its task's status and result.

use protocol::model::{FollowEnd, FollowEnded, FollowUntil, PullRequestFollow, PullRequestWatch};
use serde_json::{Value, json};

use super::waiting::{how, iso};
use crate::tools::mcp::Called;
use crate::tools::pull_requests::{counts, describe};

pub(super) fn progress(watch: &PullRequestWatch) -> String {
    let numbers = watch.numbers().iter().map(|number| format!("#{}", number.get())).collect::<Vec<_>>().join(", ");
    match &watch.read_error {
        Some(error) => {
            format!("Waiting on {numbers}. Last successful read: {}. {error}", iso(watch.snapshot.observed_at_ms))
        }
        // Not read since an update emptied what an older hub kept of it, so there's nothing to count yet.
        None if watch.snapshot.pull_requests.is_empty() => format!("Waiting on {numbers}."),
        None => format!("Waiting on {numbers}. {}", counts(&watch.snapshot)),
    }
}

pub(super) fn ending(wait: &PullRequestFollow, reason: FollowEnd) -> &'static str {
    match (reason, wait.until) {
        (FollowEnd::ChecksPassed, FollowUntil::RequiredChecks) => "every watched PR's required checks are satisfied",
        (FollowEnd::ChecksPassed, FollowUntil::AllChecks) => "all currently reported checks finished without failure",
        (FollowEnd::Merged, _) => "every watched PR has merged",
        _ => how(reason),
    }
}

pub(super) fn result(wait: &PullRequestFollow, ended: FollowEnded) -> Value {
    let Some(result) = wait.result(ended) else {
        return Called::failed("This wait has no terminal result.".into()).to_json();
    };
    let affected = result.watch.affected.iter().map(|n| format!("#{}", n.get())).collect::<Vec<_>>().join(", ");
    let reason = ending(wait, result.reason);
    let prefix =
        if affected.is_empty() { "The wait ended".to_owned() } else { format!("The wait ended for {affected}") };
    let mut text = format!("{prefix}: {reason}\n\n{}", describe(&result.watch.snapshot));
    if let Some(error) = &result.watch.read_error {
        text.push_str("\nLast read error: ");
        text.push_str(error);
    }
    if result.reason == FollowEnd::CalledOffByPerson {
        text.push_str("\nDon't start another unless the person asks.");
    }
    let mut called = Called::text(text).to_json();
    called["structuredContent"] = json!(result);
    called
}
