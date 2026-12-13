use protocol::link::Link;
use protocol::model::{AskKey, FollowId};
use protocol::worker::{FollowAnswer, StartFollow, StopFollow};
use serde_json::{Map, Value, json};

use super::super::{Caller, call_of, key_of};
use super::said::{started, stopped};
use crate::hub::tools::mcp::Called;
use crate::hub::tools::mcp::pull_requests::{numbers_schema, selection};

pub(in crate::hub::tools::mcp) const FOLLOW: &str = "follow_pull_requests";
pub(in crate::hub::tools::mcp) const STOP: &str = "stop_following";

const FOLLOW_DESCRIPTION: &str = "Follows pull requests across pushes until their checks pass or they merge, as \
    until says. Open pull requests below them in their stacks are included. You can end your turn or carry on. \
    Roundhouse sends each new problem and the end of the follow to this chat. It reports existing_problems again \
    only if they clear and return. To end the follow early, pass its link to stop_following.";

const STOP_DESCRIPTION: &str = "Stops one of this chat's follows by the link follow_pull_requests or start_workspace \
    returned. No further prompt announces a stop you requested. If the follow already ended, returns how it ended.";

pub(in crate::hub::tools::mcp) fn definitions() -> Vec<Value> {
    let follow = json!({
        "type": "object",
        "properties": {
            "pull_requests": numbers_schema(),
            "until": { "type": "string", "enum": ["required_checks", "all_checks", "merged"],
                "description": "required_checks: every followed PR's effective required checks are satisfied; optional checks may still run. all_checks: all checks currently reported for the latest revisions finish without failure. merged: every followed PR has merged; entering the queue is not completion." },
            "timeout_seconds": { "type": "integer", "minimum": 1,
                "description": "Optional longest time to follow, including time while Roundhouse is offline. Omit to follow without a deadline. You're told when it runs out." },
        },
        "required": ["pull_requests", "until"],
        "additionalProperties": false,
    });
    let stop = json!({
        "type": "object",
        "properties": { "follow": { "type": "string", "description": "The follow's link, roundhouse://follow/ and its ID." } },
        "required": ["follow"],
        "additionalProperties": false,
    });
    vec![
        json!({
            "name": FOLLOW,
            "title": "Follow pull requests",
            "description": FOLLOW_DESCRIPTION,
            "inputSchema": follow,
            "outputSchema": super::schemas::started(),
            // It adds a follow to what the hub keeps, as proposing adds a proposal, and reads GitHub.
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": true },
        }),
        json!({
            "name": STOP,
            "title": "Stop following",
            "description": STOP_DESCRIPTION,
            "inputSchema": stop,
            "outputSchema": super::schemas::stopped(),
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
    ]
}

/// Keyed by the agent's call when its CLI names it, so a hub asked again starts one follow.
pub(in crate::hub::tools::mcp) async fn follow(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let asked = match arguments(params, &caller.key) {
        Ok(asked) => asked,
        Err(problem) => return Called::error("invalid_input", problem),
    };
    match caller
        .commit(asked, async |asked| {
            caller.hub.start_queue_follow(&caller.session.workspace_id, caller.session.id.clone(), asked).await
        })
        .await
    {
        Ok(answer) => started(&answer),
        Err(error) => Called::error("refused", format!("Roundhouse couldn't start following: {}", error.message)),
    }
}

pub(in crate::hub::tools::mcp) async fn stop(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let follow = match linked(params) {
        Ok(follow) => follow,
        Err(problem) => return Called::error("invalid_input", problem),
    };
    match caller.hub.stop_follow(&caller.session.id, StopFollow { follow }).await {
        Ok(FollowAnswer { follow, .. }) => stopped(&follow),
        Err(error) => Called::error("refused", format!("Roundhouse couldn't stop following: {}", error.message)),
    }
}

pub(super) fn arguments(params: &Map<String, Value>, fallback: &AskKey) -> Result<StartFollow, String> {
    let args = params.get("arguments").and_then(Value::as_object).ok_or("give pull_requests and until")?;
    if args.keys().any(|key| !["pull_requests", "until", "timeout_seconds"].contains(&key.as_str())) {
        return Err("unknown follow argument".into());
    }
    let pull_requests = selection(params)?;
    let until =
        serde_json::from_value(args.get("until").cloned().unwrap_or(Value::Null)).map_err(|error| error.to_string())?;
    let timeout_seconds = args
        .get("timeout_seconds")
        .map(|value| {
            value
                .as_u64()
                .filter(|seconds| *seconds > 0)
                .ok_or_else(|| "timeout_seconds must be a positive integer".to_owned())
        })
        .transpose()?;
    let call = call_of(params);
    let key = key_of(call.as_ref(), fallback);
    Ok(StartFollow { pull_requests, until, timeout_seconds, call, key })
}

/// Refused, naming the kind it takes, unless it's a follow's link as Roundhouse writes one.
pub(super) fn linked(params: &Map<String, Value>) -> Result<FollowId, String> {
    let args = params.get("arguments").and_then(Value::as_object).ok_or("give the follow's link")?;
    if args.keys().any(|key| key != "follow") {
        return Err("unknown stop_following argument".into());
    }
    let written = args.get("follow").and_then(Value::as_str).ok_or("give the follow's link as text")?;
    let problem = match written.trim().parse() {
        Ok(Link::Follow(id)) => return Ok(id),
        Ok(
            other @ (Link::Workspace(_) | Link::Session(_) | Link::Proposal(_) | Link::Question(..) | Link::Queued(..)),
        ) => format!("it's a link to a {}", other.kind()),
        Err(problem) => problem.to_string(),
    };
    Err(format!(
        "Roundhouse couldn't read {written} as a follow's link: {problem}. It takes a follow's link, \
         roundhouse://follow/ and its ID, as follow_pull_requests returned it."
    ))
}
