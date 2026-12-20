use protocol::client::ApiError;
use serde::Deserialize;

use super::super::client::unavailable;

/// GitHub's device flow answers an error with a 200, so only `error` tells it from what was asked for.
#[derive(Deserialize)]
pub(super) struct DeviceFlowError {
    pub(super) error: String,
    #[serde(default)]
    pub(super) error_description: Option<String>,
    /// In seconds, given with `slow_down`.
    #[serde(default)]
    pub(super) interval: Option<u64>,
}

impl DeviceFlowError {
    pub(super) fn said(&self) -> String {
        match &self.error_description {
            Some(description) => format!("GitHub said {}: {description}", self.error),
            None => format!("GitHub said {}", self.error),
        }
    }
}

pub(super) fn refusal(what: &str, body: &str) -> ApiError {
    match serde_json::from_str::<DeviceFlowError>(body) {
        Ok(error) => unavailable(format!("asked {what}, {}", error.said())),
        Err(_) => unavailable(format!("GitHub didn't answer as asked {what}")),
    }
}
