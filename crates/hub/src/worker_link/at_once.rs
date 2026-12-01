//! Calls a worker answers at once, given only so long, since a worker that takes longer is stuck, and a caller left
//! waiting on it could hold up whatever it holds.

use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::worker::Request;

use super::WorkerLink;

/// For a call the worker does nothing slow before answering. A worker that takes this long is stuck, so the caller is
/// better told so than left waiting.
pub(crate) const ANSWERED_WITHIN: Duration = Duration::from_secs(10);

/// The request has reached the worker all the same, so it can still do what was asked.
#[derive(Debug, thiserror::Error)]
#[error("the worker didn't answer within {ANSWERED_WITHIN:?}")]
pub(crate) struct Late;

impl From<Late> for ApiError {
    fn from(late: Late) -> Self {
        ApiError::new(ErrorCode::Worker, late.to_string())
    }
}

impl WorkerLink {
    pub(crate) async fn call_at_once<R: Request>(&self, request: R) -> Result<Result<R::Reply, ApiError>, Late> {
        answered_at_once(self.call(request)).await
    }
}

pub(crate) async fn answered_at_once<T>(
    reply: impl Future<Output = Result<T, ApiError>>,
) -> Result<Result<T, ApiError>, Late> {
    tokio::time::timeout(ANSWERED_WITHIN, reply).await.map_err(|_| Late)
}
