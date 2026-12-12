use std::io;

use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::model::InstanceId;

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("instance {0} doesn't exist")]
    NotFound(InstanceId),
    #[error("this provider can't {0}")]
    Unsupported(&'static str),
    #[error("{what}")]
    Io { what: String, source: io::Error },
    #[error("{}", .0.message)]
    Answered(ApiError),
}

impl ProviderError {
    pub fn io(what: impl Into<String>, source: io::Error) -> Self {
        Self::Io { what: what.into(), source }
    }

    pub fn to_api_error(&self) -> ApiError {
        let code = match self {
            Self::NotFound(_) => ErrorCode::NotFound,
            Self::Unsupported(_) => ErrorCode::Unsupported,
            Self::Io { .. } => ErrorCode::Worker,
            Self::Answered(e) => return e.clone(),
        };
        ApiError::new(code, error_chain(self))
    }
}
