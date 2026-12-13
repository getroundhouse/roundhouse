use std::time::Duration;

use jiff::Timestamp;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Follow, FollowEnd, FollowOf, OwnPullRequest, PullRequestFollow, SessionId, Standing};
use protocol::worker::{CancelWait, ReadWait, WaitAnswer};
use serde_json::{Value, json};

use super::super::mcp::{Called, Code, RpcError};
use super::super::pull_request;
use crate::asks::Asks;

/// `tasks/get`.
pub(in super::super) async fn get(
    asks: &Asks,
    wait_poll: Duration,
    session_id: &SessionId,
    task_id: &str,
) -> Result<Value, RpcError> {
    let asked = asks.ask(session_id.clone(), ReadWait { wait: task_id.into() }).await;
    let WaitAnswer { wait, pull_request } = asked.map_err(|e| not_said(&e))?;
    // A wait is of pull requests, so the hub answering with another kind hasn't said how it stands.
    let FollowOf::PullRequests(followed) = &wait.of else {
        return Err(RpcError::new(Code::Internal, "Roundhouse's wait isn't of pull requests"));
    };
    Ok(task(&wait, followed, pull_request.as_ref(), wait_poll))
}

/// `tasks/cancel`: ends the wait, unless it has ended already.
pub(in super::super) async fn cancel(asks: &Asks, session_id: &SessionId, task_id: &str) -> Result<Value, RpcError> {
    asks.ask(session_id.clone(), CancelWait { wait: task_id.into() }).await.map_err(|e| not_said(&e))?;
    Ok(json!({ "resultType": "complete" }))
}

/// The error MCP has for a task that isn't the agent's or doesn't exist, or for the hub not saying how a wait stands,
/// which the CLI asks again after.
fn not_said(e: &ApiError) -> RpcError {
    if e.code == ErrorCode::NotFound {
        RpcError::new(Code::InvalidParams, format!("Failed to retrieve task: {}", e.message))
    } else {
        RpcError::new(Code::Internal, format!("Roundhouse couldn't say how the wait stands: {}", e.message))
    }
}

/// The CLI is told to ask after it every `wait_poll`.
pub(in crate::tools) fn task(
    wait: &Follow,
    followed: &PullRequestFollow,
    pull_request: Option<&OwnPullRequest>,
    wait_poll: Duration,
) -> Value {
    let updated_at_ms = wait.ended.map_or_else(
        || followed.watch.as_ref().map_or(wait.started_at_ms, |watch| watch.last_attempt_at_ms),
        |ended| ended.at_ms,
    );
    let mut task = json!({
        "resultType": "complete",
        "taskId": wait.id.as_str(),
        "createdAt": iso(wait.started_at_ms),
        "lastUpdatedAt": iso(updated_at_ms),
        "ttlMs": null,
        "pollIntervalMs": u64::try_from(wait_poll.as_millis()).unwrap_or(u64::MAX),
    });
    let (status, message) = match wait.ended {
        None => {
            if let Some(watch) = &followed.watch {
                task["status"] = "working".into();
                task["statusMessage"] = super::watched::progress(watch).into();
                return task;
            }
            let standing = pull_request.map_or(Standing::NoPullRequest, |own| {
                Standing::of(own.pull_request.said(), own.local, own.pull_request.checks_said())
            });
            let standing = pull_request::standing(standing);
            ("working", format!("Waiting on pull request #{}. {standing}", followed.number))
        }
        // The CLI says a task called off failed, and takes a turn to tell the agent what this says, but for one the
        // agent stopped itself. So it says who called it off, which says whether to start another.
        Some(ended) if ended.how.called_off() => {
            if followed.watch.is_some() {
                task["result"] = super::watched::result(followed, ended);
            }
            ("cancelled", called_off(ended.how).to_string())
        }
        Some(ended) => {
            task["result"] = if followed.watch.is_some() {
                super::watched::result(followed, ended)
            } else {
                Called::text(ended_text(followed, ended.how, pull_request)).to_json()
            };
            let reason =
                if followed.watch.is_some() { super::watched::ending(followed, ended.how) } else { how(ended.how) };
            ("completed", format!("The wait ended: {reason}"))
        }
    };
    task["status"] = status.into();
    task["statusMessage"] = message.into();
    task
}

/// Where the pull request stands is as last read, which for a task asked after again can be later than the read that
/// ended it.
fn ended_text(wait: &PullRequestFollow, how_it_ended: FollowEnd, pull_request: Option<&OwnPullRequest>) -> String {
    format!(
        "The wait on pull request #{} has ended: {}\n\nAs Roundhouse last read it:\n{}",
        wait.number,
        how(how_it_ended),
        pull_request::describe(pull_request)
    )
}

fn called_off(how: FollowEnd) -> &'static str {
    match how {
        FollowEnd::CalledOffByPerson => "The person stopped this wait. Don't start another unless they ask.",
        FollowEnd::Replaced => "This wait was replaced by the one started after it, which goes on.",
        // By the agent, or by closing its chat or archiving its workspace, and only those are called off.
        FollowEnd::Cancelled
        | FollowEnd::Merged
        | FollowEnd::Closed
        | FollowEnd::Conflicts
        | FollowEnd::ChecksFailed
        | FollowEnd::ChangesRequested
        | FollowEnd::LeftQueue
        | FollowEnd::Draft
        | FollowEnd::ChecksPassed
        | FollowEnd::NoPullRequest
        | FollowEnd::StackChanged
        | FollowEnd::NeedsRebase
        | FollowEnd::TimedOut
        | FollowEnd::Unavailable
        | FollowEnd::PromptTaken
        | FollowEnd::PromptNotTaken
        | FollowEnd::NotMade
        | FollowEnd::Unknown => "The wait was called off.",
    }
}

pub(super) fn how(ended: FollowEnd) -> &'static str {
    match ended {
        FollowEnd::Merged => "it's merged.",
        FollowEnd::Closed => "it was closed without being merged.",
        FollowEnd::Conflicts => "it conflicts with its base branch.",
        FollowEnd::ChecksFailed => "a check failed.",
        FollowEnd::ChangesRequested => "a reviewer asked for changes.",
        FollowEnd::LeftQueue => "it left the merge queue without merging.",
        FollowEnd::Draft => "it's a draft, which can't merge until it's marked ready.",
        FollowEnd::ChecksPassed => "its checks have run, and none failed.",
        FollowEnd::NoPullRequest => "the branch has no pull request any more, or has another one.",
        FollowEnd::Cancelled => "it was called off.",
        FollowEnd::CalledOffByPerson => "the person stopped it.",
        FollowEnd::Replaced => "the wait started after it replaced it.",
        FollowEnd::StackChanged => "its stack dependencies or destination changed.",
        FollowEnd::NeedsRebase => "its stack needs rebasing.",
        FollowEnd::TimedOut => "the requested deadline was reached.",
        FollowEnd::Unavailable => "GitHub is no longer accessible for this wait.",
        // Only a start's follow ends so, and it's never told by its task.
        FollowEnd::PromptTaken | FollowEnd::PromptNotTaken | FollowEnd::NotMade | FollowEnd::Unknown => {
            "for a reason only a newer Roundhouse can name."
        }
    }
}

/// A time as MCP's tasks give one: ISO 8601, in UTC.
pub(in crate::tools) fn iso(at_ms: i64) -> String {
    format!("{:.3}", Timestamp::from_millisecond(at_ms).unwrap_or_default())
}
