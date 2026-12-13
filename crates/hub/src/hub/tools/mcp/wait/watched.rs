//! What a wait on explicit pull requests says, as its task's status and result.

use protocol::model::{FollowEnd, FollowEnded, FollowUntil, PullRequestFollow, PullRequestWatch};
use serde_json::{Value, json};

use super::waiting::{called_off, how};
use crate::hub::tools::mcp::Called;
use crate::hub::tools::mcp::pull_requests::{counts, watch};
use crate::hub::tools::mcp::values::time as iso;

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
        return Called::error("missing_result", "This wait has no terminal result.").to_json();
    };
    let mut body = watch(&result.watch);
    body["until"] = json!(wait.until);
    body["outcome"] = json!(result.outcome);
    body["reason"] = json!(result.reason);
    body["ended_at"] = json!(iso(result.ended_at_ms));
    if result.reason == FollowEnd::CalledOffByPerson {
        body["instruction"] = json!(called_off(result.reason));
    }
    Called::record(body).to_json()
}
