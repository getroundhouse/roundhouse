//! Both PR reads, follow receipts and older waits show GitHub observations the same way.
//! The checkout's local state belongs only to the branch read.
use protocol::model::{MergeState, PrState, PullRequest, PullRequestWatch, PullRequestsSnapshot, QueueState, Review};
use serde_json::{Value, json};

use crate::hub::tools::mcp::values::{optional, time};

pub(in crate::hub::tools::mcp) fn snapshot(snapshot: &PullRequestsSnapshot) -> Value {
    let rows: Vec<_> = snapshot.pull_requests.iter().map(record).collect();
    json!({"repository":snapshot.repository.name_with_owner, "observed_at":time(snapshot.observed_at_ms),
        "pull_requests":rows})
}

pub(in crate::hub::tools::mcp) fn watch(watch: &PullRequestWatch) -> Value {
    let mut body = snapshot(&watch.snapshot);
    body["requested"] = json!(watch.requested.numbers());
    if let Some(deadline) = watch.deadline_at_ms {
        body["deadline"] = json!(time(deadline));
    }
    if let Some(error) = &watch.read_error {
        body["last_read_error"] = json!(error);
        body["last_attempt_at"] = json!(time(watch.last_attempt_at_ms));
    }
    if !watch.affected.is_empty() {
        body["affected"] = json!(watch.affected);
    }
    body
}

pub(in crate::hub::tools::mcp) fn record(row: &PullRequest) -> Value {
    let pr = row.said();
    let mut item = summary(pr.state, pr.merge_state, pr.review, pr.queue.is_some_and(QueueState::holds), pr.is_draft);
    item["number"] = json!(row.number);
    item["title"] = json!(pr.about.title);
    item["url"] = json!(pr.about.url);
    item["observed_at"] = json!(time(row.summary.read_at_ms));
    item["head"] = json!(pr.head);
    item["base_branch"] = json!(pr.base_branch);
    item["base"] = json!(pr.base);
    item["mergeable"] = json!(pr.mergeable);
    if let Some(queue) = pr.queue {
        item["queue"] = json!(match queue {
            QueueState::AwaitingChecks => "awaiting_checks",
            QueueState::Locked => "locked",
            QueueState::Mergeable => "mergeable",
            QueueState::Queued => "queued",
            QueueState::Unmergeable => "unmergeable",
            QueueState::Unknown => "unknown",
        });
    }
    if let Some(stack) = row.stack_said() {
        item["stack"] =
            json!({"destination":stack.destination, "dependencies":stack.dependencies, "linear":stack.linear});
    }
    if let Some(read) = &row.checks {
        let checks = &read.said;
        let entries: Vec<_> = checks
            .checks
            .iter()
            .map(|c| {
                optional(json!({
                    "name":c.name,"source":c.source,"state":c.state,"failure":c.failure_reason(),"url":c.url,
                    "required":checks.requirements_known.then_some(c.required)
                }))
            })
            .collect();
        item["checks"] = json!({"observed_at":time(read.read_at_ms),"revision":checks.revision,
            "requirements_known":checks.requirements_known,"items":entries});
    }
    item
}

pub(in crate::hub::tools::mcp) fn summary(
    state: PrState,
    merge_state: MergeState,
    review: Review,
    queued: bool,
    draft: bool,
) -> Value {
    let state = match state {
        PrState::Open => "open",
        PrState::Closed => "closed",
        PrState::Merged => "merged",
        PrState::Unknown => "unknown",
    };
    let merge = match merge_state {
        MergeState::Behind => "behind",
        MergeState::Blocked => "blocked",
        MergeState::Clean => "clean",
        MergeState::Dirty => "dirty",
        MergeState::Draft => "draft",
        MergeState::HasHooks => "has_hooks",
        MergeState::Unstable => "unstable",
        MergeState::Computing => "computing",
        MergeState::Unknown => "unknown",
    };
    let review = match review {
        Review::Approved => "approved",
        Review::ChangesRequested => "changes_requested",
        Review::Required => "required",
        Review::NotRequired => "not_required",
        Review::Unknown => "unknown",
    };
    json!({"state":state,"draft":draft,"queued":queued,"merge_state":merge,"review":review})
}
