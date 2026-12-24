use serde::{Deserialize, Serialize};

use super::hello::HubRefusing;
use crate::model::{TitleError, ToolServerHeaderError, ToolServerNameError, ToolServerUrlError};

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ApiError {
    #[n(1)]
    pub code: ErrorCode,
    #[n(2)]
    pub message: String,
    /// What a hub that refuses a hello for its versions says of itself. Any other error leaves it out, and so does a
    /// hub of a build from before it was said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub hub: Option<Box<HubRefusing>>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    #[n(1)]
    Unauthorized,
    /// The first request wasn't `Hello`, or the versions don't match.
    #[n(2)]
    VersionMismatch,
    #[n(3)]
    NotFound,
    #[n(4)]
    InvalidRequest,
    #[n(5)]
    Conflict,
    /// Asking again with `force` would go ahead, at the cost the message describes.
    #[n(6)]
    NeedsForce,
    /// A name is in use, or the branch, folder of branches or directory it would need is.
    #[n(7)]
    NameTaken,
    #[n(8)]
    Worker,
    /// What it needs isn't there, such as GitHub's CLI or what's left of its hourly limit, so asking again won't help.
    #[n(9)]
    Unavailable,
    #[n(10)]
    Internal,
    /// The hub, worker or provider doesn't know the request, or can't read it, because it's older than
    /// whoever asked. The caller hides, disables or does without whatever needed it.
    #[n(11)]
    Unsupported,
    #[serde(other)]
    #[n(12)]
    Unknown,
}

/// Puts `error` and each of its causes on one line. [`ApiError`] only holds text, so this is what keeps the cause when
/// a lower error crosses a process.
pub fn error_chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), hub: None }
    }

    pub fn versions_differ(message: impl Into<String>, hub: HubRefusing) -> Self {
        Self { hub: Some(Box::new(hub)), ..Self::new(ErrorCode::VersionMismatch, message) }
    }

    /// The error for a request from a newer peer that `reader`, such as "this hub", doesn't know, or can't read.
    pub fn unsupported_request(reader: &str, build: &str, unreadable: Option<&serde_json::Error>) -> Self {
        let message = match unreadable {
            None => format!("{reader}, version {build}, doesn't know that request"),
            Some(error) => format!("{reader}, version {build}, can't read that request: {error}"),
        };
        Self::new(ErrorCode::Unsupported, message)
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

impl From<TitleError> for ApiError {
    fn from(e: TitleError) -> Self {
        ApiError::new(ErrorCode::InvalidRequest, e.to_string())
    }
}

impl From<ToolServerNameError> for ApiError {
    fn from(e: ToolServerNameError) -> Self {
        ApiError::new(ErrorCode::InvalidRequest, e.to_string())
    }
}

impl From<ToolServerUrlError> for ApiError {
    fn from(e: ToolServerUrlError) -> Self {
        ApiError::new(ErrorCode::InvalidRequest, e.to_string())
    }
}

impl From<ToolServerHeaderError> for ApiError {
    fn from(e: ToolServerHeaderError) -> Self {
        ApiError::new(ErrorCode::InvalidRequest, e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_chain_names_every_cause_in_order() {
        #[derive(Debug)]
        struct Outer(std::io::Error);
        impl std::fmt::Display for Outer {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("opening the log")
            }
        }
        impl std::error::Error for Outer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }

        let error = Outer(std::io::Error::other("disk full"));

        assert_eq!(error_chain(&error), "opening the log: disk full");
    }
}
