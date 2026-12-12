use super::{
    Asks, Called, CheckState, Map, PullRequest, PullRequestSelection, PullRequestsSnapshot, ReadPullRequests,
    SessionId, Value, json,
};

pub(in crate::tools) const READ: &str = "get_pull_requests";

/// What `pull_requests` takes, which following takes too.
pub(in crate::tools) fn numbers_schema() -> Value {
    json!({
        "type": "array", "items": { "type": "integer", "minimum": 1, "maximum": 2_147_483_647 },
        "minItems": 1, "uniqueItems": true,
        "description": "PR numbers in this workspace's repository. Open PRs below them in their GitHub stacks are included. Give a stack's top PR to cover the stack; order does not matter."
    })
}

pub(in crate::tools) fn definition() -> Value {
    json!({
        "name": READ,
        "title": "Get pull requests",
        "description": "Reads explicit pull requests and their open lower GitHub stack dependencies, in this workspace's repository on github.com, which Roundhouse reads as its default GitHub login. Returns current revisions, checks and effective requirements, mergeability, queue and review state, and the time read. Uses the same scope as follow_pull_requests. Does not switch branches. A PR in the queue has not yet merged. Follow them with follow_pull_requests instead of reading them again and again.",
        "inputSchema": {
            "type": "object", "properties": { "pull_requests": numbers_schema() }, "required": ["pull_requests"],
            "additionalProperties": false,
        },
        "annotations": { "readOnlyHint": true, "openWorldHint": true }
    })
}

pub(in crate::tools) async fn read(asks: &Asks, session: &SessionId, params: &Map<String, Value>) -> Value {
    let selection = read_arguments(params);
    let selection = match selection {
        Ok(selection) => selection,
        Err(error) => return Called::failed(error).to_json(),
    };
    match asks.ask(session.clone(), ReadPullRequests { pull_requests: selection }).await {
        Ok(snapshot) => {
            let mut result = Called::text(describe(&snapshot)).to_json();
            result["structuredContent"] = json!(snapshot);
            result
        }
        Err(error) => {
            Called::failed(format!("Roundhouse couldn't read the pull requests: {}", error.message)).to_json()
        }
    }
}

pub(super) fn read_arguments(params: &Map<String, Value>) -> Result<PullRequestSelection, String> {
    let args = params.get("arguments").and_then(Value::as_object).ok_or("give pull_requests")?;
    if args.keys().any(|key| key != "pull_requests") {
        return Err("unknown read argument".into());
    }
    selection(params)
}

pub(in crate::tools) fn selection(params: &Map<String, Value>) -> Result<PullRequestSelection, String> {
    let args = params.get("arguments").ok_or("give pull_requests")?;
    serde_json::from_value(args["pull_requests"].clone()).map_err(|error| error.to_string())
}

pub(in crate::tools) fn describe(snapshot: &PullRequestsSnapshot) -> String {
    let mut lines = vec![format!(
        "{} — read at {}. {}",
        snapshot.repository.name_with_owner,
        super::super::wait::iso(snapshot.observed_at_ms),
        counts(snapshot)
    )];
    for row in &snapshot.pull_requests {
        let pr = row.said();
        let stack = row.stack_said();
        lines.push(format!(
            "#{}: {} — {}\nHead: {}. Destination: {}. State: {:?}. Mergeability: {:?}. Linear: {:?}. Queue: {:?}. \
             Review: {:?}.",
            row.number.get(),
            pr.about.title,
            pr.about.url,
            pr.head,
            stack.map_or(pr.base_branch.as_str(), |stack| stack.destination.as_str()),
            pr.state,
            pr.mergeable,
            stack.and_then(|stack| stack.linear),
            pr.queue,
            pr.review
        ));
        for check in row.checks_said().iter().flat_map(|checks| &checks.checks) {
            lines.push(format!(
                "  {}: {:?}{}{}",
                check.name,
                check.state,
                if check.required { " (required)" } else { " (optional)" },
                check.url.as_ref().map_or_else(String::new, |url| format!(" — {url}"))
            ));
        }
    }
    lines.join("\n")
}

pub(in crate::tools) fn counts(snapshot: &PullRequestsSnapshot) -> String {
    let (mut passed, mut pending, mut failed) = (0, 0, 0);
    let checks = snapshot.pull_requests.iter().filter_map(PullRequest::checks_said);
    for check in checks.flat_map(|checks| &checks.checks) {
        match check.state {
            CheckState::Passed => passed += 1,
            CheckState::Failed => failed += 1,
            CheckState::Pending | CheckState::Unknown => pending += 1,
        }
    }
    format!("Checks: {passed} passed, {pending} running or unknown, {failed} failed.")
}
