//! A read's errors, by what they mean to the caller: [`ErrorCode::Conflict`] for pull requests that moved while read,
//! which reading again can get past, [`ErrorCode::NotFound`] for a pull request GitHub doesn't have,
//! [`ErrorCode::Unavailable`] and [`ErrorCode::Unsupported`] for what reading again won't change, and
//! [`ErrorCode::Worker`] for what may pass.

use protocol::client::{ApiError, ErrorCode};
use protocol::model::PullRequestNumber;
use serde_json::Value;

/// Reading again may get past it, once `gh` has logged in again or the default has another token, so waits go on.
pub(super) fn token_refused() -> ApiError {
    ApiError::new(ErrorCode::Worker, "GitHub refused the token the pull requests are read with")
}

pub(crate) fn incomplete() -> ApiError {
    ApiError::new(ErrorCode::Worker, "GitHub's answer was incomplete, so nothing of it was taken")
}

pub(super) fn changed() -> ApiError {
    ApiError::new(
        ErrorCode::Conflict,
        "the pull requests kept changing while they were read, as when a branch is pushed or the branch they go into \
         moves; read them again shortly",
    )
}

pub(crate) fn string(value: &Value, key: &str) -> Result<String, ApiError> {
    value[key].as_str().map(str::to_owned).ok_or_else(incomplete)
}

pub(crate) fn array<'a>(value: &'a Value, key: &str) -> Result<&'a Vec<Value>, ApiError> {
    value[key].as_array().ok_or_else(incomplete)
}

/// The cursor of a connection's next page, or `None` on its last.
pub(super) fn next(connection: &Value) -> Result<Option<String>, ApiError> {
    match connection["pageInfo"]["hasNextPage"].as_bool() {
        Some(false) => Ok(None),
        Some(true) => string(&connection["pageInfo"], "endCursor").map(Some),
        None => Err(incomplete()),
    }
}

/// GitHub's hourly GraphQL limit for a token. It counts points, not calls: a query costs one, or more when it asks for
/// lists within lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateLimit {
    pub limit: u32,
    pub remaining: u32,
    pub resets_at_ms: i64,
}

pub(super) fn usage(answer: &Value) -> Option<RateLimit> {
    let usage = answer.pointer("/data/rateLimit").filter(|usage| usage.is_object())?;
    let count = |key: &str| usage[key].as_u64().and_then(|n| u32::try_from(n).ok());
    let resets_at = usage["resetAt"].as_str()?.parse::<jiff::Timestamp>().ok()?;
    Some(RateLimit { limit: count("limit")?, remaining: count("remaining")?, resets_at_ms: resets_at.as_millisecond() })
}

/// GitHub answered for the repository, and has no pull request `number` in it, as for one it deleted or an issue's
/// number. A repository it doesn't show says nothing of what's in it, so that's [`failed`].
pub(super) fn not_there(number: PullRequestNumber) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("GitHub has no pull request #{}", number.get()))
}

/// `error` was about pull request `about`, if any.
pub(super) fn failed_about(error: &Value, about: Option<PullRequestNumber>) -> ApiError {
    match about {
        Some(number) if error["type"] == "NOT_FOUND" => not_there(number),
        _ => failed(error),
    }
}

/// A schema lacking what's asked, as on a GitHub Enterprise Server from before stacks, is `Unsupported`.
pub(crate) fn failed(error: &Value) -> ApiError {
    let kind = error["type"].as_str().unwrap_or_default();
    let message = error["message"].as_str().unwrap_or("GitHub said nothing more");
    let unsupported = kind == "undefinedField" || message.contains("doesn't exist on type");
    let code = match kind {
        _ if unsupported => ErrorCode::Unsupported,
        "NOT_FOUND" | "FORBIDDEN" | "UNAUTHORIZED" => ErrorCode::Unavailable,
        _ => ErrorCode::Worker,
    };
    ApiError::new(code, format!("GitHub couldn't be read: {message}"))
}
