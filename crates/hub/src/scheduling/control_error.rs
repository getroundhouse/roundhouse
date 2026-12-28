use protocol::client::{ApiError, ErrorCode};

use super::SubmitError;
use crate::store::StoreError;

/// Why the agent didn't do what it was asked, or may not have.
#[derive(Debug, thiserror::Error)]
pub enum ControlError {
    #[error("the chat's agent isn't running")]
    NotRunning,
    #[error("the agent has exited")]
    Gone,
    #[error("the agent can't do that while its turn runs, so try again once it ends")]
    AfterTheTurn,
    #[error("the agent's machine can't be reached, so nothing was sent to it. Try again once it's connected.")]
    NotSent,
    #[error("the chat was stopped before the agent was asked")]
    Stopped,
    /// In the agent's words, or those of whatever kept it from starting.
    #[error("{0}")]
    Refused(String),
    #[error("Roundhouse can't tell whether the agent did it, so check before trying again: {0}")]
    Unconfirmed(String),
    #[error(transparent)]
    Submit(#[from] SubmitError),
}

impl From<StoreError> for ControlError {
    fn from(error: StoreError) -> Self {
        Self::Submit(error.into())
    }
}

impl From<ApiError> for ControlError {
    fn from(error: ApiError) -> Self {
        Self::Submit(error.into())
    }
}

impl From<ControlError> for ApiError {
    fn from(error: ControlError) -> Self {
        let code = match error {
            ControlError::Submit(error) => return error.into(),
            ControlError::NotRunning
            | ControlError::Gone
            | ControlError::AfterTheTurn
            | ControlError::NotSent
            | ControlError::Stopped => ErrorCode::Conflict,
            ControlError::Refused(_) | ControlError::Unconfirmed(_) => ErrorCode::Worker,
        };
        ApiError::new(code, error.to_string())
    }
}
