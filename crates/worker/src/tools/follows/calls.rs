use protocol::link::Link;
use protocol::model::{FollowId, SessionId};
use protocol::worker::{FollowAnswer, StartFollow, StopFollow};
use serde_json::{Map, Value, json};

use super::said::{started, stopped};
use crate::asks::Asks;
use crate::tools::mcp::Called;
use crate::tools::pull_requests::{numbers_schema, selection};
use crate::tools::{call_of, key_of};

pub(in crate::tools) const FOLLOW: &str = "follow_pull_requests";
pub(in crate::tools) const STOP: &str = "stop_following";

/// *Unconfirmed:* the words.
const FOLLOW_DESCRIPTION: &str = "Follows explicit pull requests and their open lower stack dependencies until a \
    condition, and returns at once with the follow's link. From then on Roundhouse tells you in this chat, as a \
    prompt, of each problem once, such as a check failing, a conflict, a request for changes or leaving the merge \
    queue, and of its stopping: at the condition, when a pull request closes or is gone, at the timeout, or when the \
    person stops it. It goes on following past a problem, so you can fix it and push, or stop following with \
    stop_following. Follows new pushed revisions without switching branches. You may end your turn: use this instead of polling GitHub or sleeping. \
    Each call starts another follow. It never rebases, pushes, queues or merges anything.";

/// *Unconfirmed:* the words.
const STOP_DESCRIPTION: &str = "Stops one of this chat's follows, by the link follow_pull_requests returned, which \
    each prompt about it names too. You aren't told it stopped, since you stopped it. One that has already stopped \
    stays as it stopped, and this says how.";

pub(in crate::tools) fn definitions() -> Vec<Value> {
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
            // It adds a follow to what the hub keeps, as proposing adds a proposal, and reads GitHub.
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": true },
        }),
        json!({
            "name": STOP,
            "title": "Stop following",
            "description": STOP_DESCRIPTION,
            "inputSchema": stop,
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
    ]
}

/// Keyed by the agent's call when its CLI names it, so a hub asked again starts one follow.
pub(in crate::tools) async fn follow(asks: &Asks, session: &SessionId, params: &Map<String, Value>) -> Called {
    let asked = match arguments(params) {
        Ok(asked) => asked,
        Err(problem) => return Called::failed(problem),
    };
    match asks.ask(session.clone(), asked).await {
        Ok(answer) => started(&answer),
        Err(error) => Called::failed(format!("Roundhouse couldn't start following: {}", error.message)),
    }
}

pub(in crate::tools) async fn stop(asks: &Asks, session: &SessionId, params: &Map<String, Value>) -> Called {
    let follow = match linked(params) {
        Ok(follow) => follow,
        Err(problem) => return Called::failed(problem),
    };
    match asks.ask(session.clone(), StopFollow { follow }).await {
        Ok(FollowAnswer { follow, .. }) => stopped(&follow),
        Err(error) => Called::failed(format!("Roundhouse couldn't stop following: {}", error.message)),
    }
}

pub(super) fn arguments(params: &Map<String, Value>) -> Result<StartFollow, String> {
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
    let key = key_of(call.as_ref());
    Ok(StartFollow { pull_requests, until, timeout_seconds, call, key })
}

/// Refused, naming the kind it takes, unless it's a follow's link as Roundhouse writes one.
pub(super) fn linked(params: &Map<String, Value>) -> Result<FollowId, String> {
    let args = params.get("arguments").and_then(Value::as_object).ok_or("give the follow's link")?;
    if args.keys().any(|key| key != "follow") {
        return Err("unknown stop_following argument".into());
    }
    let written = args.get("follow").and_then(Value::as_str).ok_or("give the follow's link as text")?;
    match written.trim().parse() {
        Ok(Link::Follow(id)) => Ok(id),
        Err(problem) => Err(format!(
            "Roundhouse couldn't read {written} as a follow's link: {problem}. It takes a follow's link, \
             roundhouse://follow/ and its ID, as follow_pull_requests returned it."
        )),
    }
}
