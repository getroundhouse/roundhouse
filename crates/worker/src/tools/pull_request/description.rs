use protocol::model::{OwnPullRequest, QueueState, SessionId, Standing};
use protocol::worker::{PullRequestAnswer, ReadPullRequest};
use serde_json::{Value, json};

use super::super::mcp::Called;
use crate::asks::Asks;
use crate::tools::pull_requests;
use crate::tools::schema::{object, text};

pub(in super::super) const NAME: &str = "get_pull_request";

// Only the 2025 protocol lists this tool.
const DESCRIPTION: &str = "Says where the pull request of the branch checked out in this workspace stands on \
    GitHub: open, a draft, merged or closed; whether it's in the merge queue; its checks on its newest commit; its \
    review; whether it conflicts; and how this worktree differs from it. Roundhouse reads it from GitHub when asked, \
    waiting a few seconds when it read it just before, within its share of GitHub's hourly limit, and works out \
    what's in the way of merging it, so use this rather than `gh pr view`, `gh pr checks` or your own loop. A \
    pull request in the merge queue isn't merged until this says it's merged.";

pub(in super::super) fn definition() -> Value {
    json!({
        "name": NAME,
        "title": "Get the pull request",
        "outputSchema":schema(),
        "description": DESCRIPTION,
        "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
        "annotations": { "readOnlyHint": true, "openWorldHint": true },
    })
}

pub(in super::super) async fn call(asks: &Asks, session_id: &SessionId) -> Called {
    match asks.ask(session_id.clone(), ReadPullRequest).await {
        Ok(PullRequestAnswer { pull_request }) => Called::record(describe(pull_request.as_ref())),
        Err(e) => Called::error(
            "read_failed",
            format!("Roundhouse couldn't say where the pull request stands: {}", e.message),
        ),
    }
}

fn schema() -> Value {
    let count = json!({"type":"integer","minimum":0});
    let local = object(
        &["uncommitted", "ahead", "behind"],
        json!({
            "uncommitted":count,"ahead":count,"behind":count
        }),
    );
    object(
        &["pull_request"],
        json!({
            "pull_request":{"oneOf":[{"type":"null"},pull_requests::schemas::record()]},
            "standing":text(), "worktree":local
        }),
    )
}

pub(in super::super) fn describe(pull_request: Option<&OwnPullRequest>) -> Value {
    let Some(own) = pull_request else {
        return json!({"pull_request":null});
    };
    let pr = &own.pull_request;
    let stands = Standing::of(pr.said(), own.local, pr.checks_said());
    let mut body = json!({"pull_request":pull_requests::record(pr)});
    if !matches!(stands, Standing::Merged | Standing::Closed) {
        body["standing"] = json!(standing(stands));
        body["worktree"] = json!(own.local);
    }
    body
}

pub(in super::super) fn standing(standing: Standing) -> String {
    match standing {
        Standing::NoPullRequest => "This workspace's branch has no pull request on GitHub.".to_string(),
        Standing::Merged => "It's merged.".to_string(),
        Standing::Closed => "It's closed, without being merged.".to_string(),
        Standing::Queued(queue) => queued(queue).to_string(),
        Standing::Uncommitted(files) => format!(
            "This worktree has {} changed and not committed, so what GitHub says is about an older commit.",
            count(files, "file", "files")
        ),
        Standing::Diverged => "This worktree and the pull request each have commits the other doesn't.".to_string(),
        Standing::Behind(commits) => {
            format!("The pull request has {} that this worktree doesn't.", count(commits, "commit", "commits"))
        }
        Standing::Unpushed(commits) => format!(
            "{} here {} on the pull request yet, so what GitHub says is about an older commit.",
            count(commits, "commit", "commits"),
            if commits == 1 { "isn't" } else { "aren't" }
        ),
        Standing::Conflicts => {
            "It conflicts with its base branch, so it can't merge until that's resolved.".to_string()
        }
        Standing::ChangesRequested => "A reviewer has asked for changes.".to_string(),
        Standing::Draft => "It's a draft, so it can't merge until it's marked ready.".to_string(),
        Standing::ChecksFailed(checks) => {
            format!("{} failed, so it can't merge as it is.", count(checks.failed, "check", "checks"))
        }
        Standing::ChecksRunning(checks) => format!(
            "Its checks are still running: {} of {} are done.",
            checks.passed + checks.failed,
            checks.passed + checks.failed + checks.pending
        ),
        Standing::Reading => "Roundhouse hasn't read its checks yet, so it can't say what's in the way.".to_string(),
        Standing::ReviewRequired => "It needs a review before it can merge.".to_string(),
        Standing::Blocked => {
            "The repository's rules hold it back, such as needing it up to date with its base branch.".to_string()
        }
        Standing::Checking => "GitHub is still working out whether it can merge, which takes a moment.".to_string(),
        Standing::Ready => "It's ready to merge.".to_string(),
        Standing::Unknown => {
            "GitHub said something about it that Roundhouse can't read, so look at the pull request itself.".to_string()
        }
    }
}

fn queued(queue: QueueState) -> &'static str {
    match queue {
        QueueState::AwaitingChecks => {
            "It's in the merge queue, waiting on the checks the queue runs, so it isn't merged yet."
        }
        QueueState::Locked => "It's in the merge queue, which is held for now, so it isn't merged yet.",
        QueueState::Mergeable => {
            "It's in the merge queue and has passed, so it merges when its turn comes. It isn't \
            merged yet."
        }
        QueueState::Queued => "It's in the merge queue, waiting its turn, so it isn't merged yet.",
        QueueState::Unmergeable => "It's in the merge queue but can't merge, so it's leaving the queue.",
        QueueState::Unknown => "It's in the merge queue, so it isn't merged yet.",
    }
}

fn count(n: u32, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}
