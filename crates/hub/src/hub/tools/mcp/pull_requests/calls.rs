use super::{
    Called, Caller, CheckState, Map, PullRequest, PullRequestSelection, PullRequestsSnapshot, ReadPullRequests, Value,
    json,
};

pub(in crate::hub::tools::mcp) const READ: &str = "get_pull_requests";

/// What `pull_requests` takes, which following takes too.
pub(in crate::hub::tools::mcp) fn numbers_schema() -> Value {
    json!({
        "type": "array", "items": { "type": "integer", "minimum": 1, "maximum": 2_147_483_647 },
        "minItems": 1, "uniqueItems": true,
        "description": "PR numbers in this workspace's repository. Open PRs below them in their GitHub stacks are included. Give a stack's top PR to cover the stack; order does not matter."
    })
}

pub(in crate::hub::tools::mcp) fn definition() -> Value {
    json!({
        "name": READ,
        "title": "Get pull requests",
        "outputSchema": super::schemas::snapshot(),
        "description": "Reads explicit pull requests and their open lower GitHub stack dependencies, in this workspace's repository on github.com, which Roundhouse reads as its default GitHub login. Returns current revisions, checks and effective requirements, mergeability, queue and review state, and the time read. Uses the same scope as follow_pull_requests. Does not switch branches. A PR in the queue has not yet merged. Follow them with follow_pull_requests instead of reading them again and again.",
        "inputSchema": {
            "type": "object", "properties": { "pull_requests": numbers_schema() }, "required": ["pull_requests"],
            "additionalProperties": false,
        },
        "annotations": { "readOnlyHint": true, "openWorldHint": true }
    })
}

pub(in crate::hub::tools::mcp) async fn read(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let selection = match read_arguments(params) {
        Ok(selection) => selection,
        Err(error) => return Called::error("invalid_input", error),
    };
    match caller.hub.remote_for_agent(&caller.session.workspace_id, ReadPullRequests { pull_requests: selection }).await
    {
        Ok(snapshot) => Called::record(super::snapshot(&snapshot)),
        Err(error) => {
            Called::error("read_failed", format!("Roundhouse couldn't read the pull requests: {}", error.message))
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

pub(in crate::hub::tools::mcp) fn selection(params: &Map<String, Value>) -> Result<PullRequestSelection, String> {
    let args = params.get("arguments").ok_or("give pull_requests")?;
    serde_json::from_value(args["pull_requests"].clone()).map_err(|error| error.to_string())
}

pub(in crate::hub::tools::mcp) fn counts(snapshot: &PullRequestsSnapshot) -> String {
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
