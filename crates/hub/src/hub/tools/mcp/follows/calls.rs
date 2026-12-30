use protocol::client::ApiError;
use protocol::model::{AskKey, FollowId};
use protocol::worker::{FollowAnswer, StartFollow, StopFollow};
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::super::{Caller, call_of, key_of};
use super::said::{started, stopped};
use crate::error::internal;
use crate::hub::tools::mcp::Called;
use crate::hub::tools::mcp::pull_requests::{numbers_schema, selection};
use crate::store::operations::Saved;

pub(in crate::hub::tools::mcp) const FOLLOW: &str = "follow_pull_requests";
pub(in crate::hub::tools::mcp) const STOP: &str = "stop_following";

const FOLLOW_DESCRIPTION: &str = "Follows pull requests across pushes until their checks pass or they merge. \
    Returns existing_problems now, then sends new problems and the final result as prompts. You can end your turn. \
    Outside the queue, required_checks and merged send one early_check_failure per PR revision if a job fails or \
    times out while required checks are pending. A required check can depend on a job marked required: false.";

const STOP_DESCRIPTION: &str = "Stops one of this chat's follows by its follow_id. No further prompt announces a stop you requested. If the follow already ended, returns how it ended.";

pub(in crate::hub::tools::mcp) fn definitions() -> Vec<Value> {
    let follow = json!({
        "type": "object",
        "properties": {
            "pull_requests": numbers_schema(),
            "until": { "type": "string", "enum": ["required_checks", "all_checks", "merged"],
                "description": "required_checks waits for required checks to pass, all_checks for all reported checks to pass, \
                    merged for the merge itself. A merge satisfies any goal. Each requested PR must meet the goal or close. \
                    Reopened PRs count again while the follow is active." },
            "timeout_seconds": { "type": "integer", "minimum": 1,
                "description": "Optional longest time to follow, including time while Roundhouse is offline. Omit to follow without a deadline. You're told when it runs out." },
        },
        "required": ["pull_requests", "until"],
        "additionalProperties": false,
    });
    let stop = json!({
        "type": "object",
        "properties": { "follow_id": { "type": "string", "description": "The ID returned in follow_id." } },
        "required": ["follow_id"],
        "additionalProperties": false,
    });
    vec![
        super::chat::definition(),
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
    match start(caller, asked).await {
        Ok(answer) => started(&answer),
        Err(error) => Called::error("refused", format!("Roundhouse couldn't start following: {}", error.message)),
    }
}

async fn start(caller: &Caller<'_>, asked: StartFollow) -> Result<FollowAnswer, ApiError> {
    #[derive(Serialize)]
    struct Compared<'a> {
        method: &'static str,
        #[serde(flatten)]
        asked: &'a StartFollow,
    }

    let (hub, method) = (caller.hub, "start_follow");
    let attempt = caller.attempt(&hub.follow_writes, method, &asked.key, &Compared { method, asked: &asked })?;
    let write = Box::pin(hub.start_pull_request_follow(&caller.chat.workspace_id, caller.chat.chat_id.clone(), asked));
    let replay = async |saved| {
        let Saved::Follow(id) = saved else { return Err(internal("another call's receipt")) };
        hub.replay_follow(id).await
    };
    caller.commit(attempt, async |operation| operation.run(write).await, replay).await
}

pub(in crate::hub::tools::mcp) async fn stop(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let follow = match follow_id(params) {
        Ok(follow) => follow,
        Err(problem) => return Called::error("invalid_input", problem),
    };
    match caller.hub.stop_follow(&caller.chat.chat_id, StopFollow { follow }).await {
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

pub(super) fn follow_id(params: &Map<String, Value>) -> Result<FollowId, String> {
    let args = params.get("arguments").and_then(Value::as_object).ok_or("give follow_id")?;
    if args.keys().any(|key| key != "follow_id") {
        return Err("unknown stop_following argument".into());
    }
    let id = args
        .get("follow_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty() && !id.contains("://"))
        .ok_or("give the ID returned in follow_id")?;
    Ok(id.into())
}
