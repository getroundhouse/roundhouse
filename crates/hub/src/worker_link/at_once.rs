//! Calls a worker answers soon, given only so long, since a worker that takes longer is stuck, and a caller left
//! waiting on it could hold up whatever it holds.

use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::worker::Request;

use super::WorkerLink;

/// For a call the worker does nothing slow before answering. A worker that takes this long is stuck, so the caller is
/// better told so than left waiting.
pub(crate) const ANSWERED_WITHIN: Duration = Duration::from_secs(10);

/// For a save of a file in a worktree, which a person waits for with the file in front of them. Its patch holds the
/// lines taken away and the lines put in, so for a file of up to 4 MB rewritten whole, about 8 MB, which takes
/// 8 × 8 / 6 ≈ 11 s at the 6 Mbit/s [`READ_ANSWERED_WITHIN`] allows for. The worker then waits for its other saves,
/// and reads and writes the file and makes sure it's on the disk, 8 s at 1 MB/s, a slow disk under load. So the
/// largest save over the slowest link fits with some to spare, and a usual one, of a few lines, can wait behind
/// several. A worker that takes longer is stuck.
pub(crate) const SAVE_ANSWERED_WITHIN: Duration = Duration::from_secs(30);

/// For a read of a file in a worktree, which comes whole. An image of up to 64 MB comes as base64, about 90 MB, which
/// takes 90 × 8 / 6 = 120 s at 6 Mbit/s, so this lets the largest come over a link to another machine that fast. Text
/// is at most 4 MB, so it's never near it.
pub(crate) const READ_ANSWERED_WITHIN: Duration = Duration::from_mins(2);

/// The request has reached the worker all the same, so it can still do what was asked.
#[derive(Debug, thiserror::Error)]
#[error("the worker didn't answer within {0:?}")]
pub(crate) struct Late(Duration);

impl From<Late> for ApiError {
    fn from(late: Late) -> Self {
        ApiError::new(ErrorCode::Worker, late.to_string())
    }
}

impl WorkerLink {
    pub(crate) async fn call_at_once<R: Request>(&self, request: R) -> Result<Result<R::Reply, ApiError>, Late> {
        answered_at_once(self.call(request)).await
    }

    pub(crate) async fn call_within<R: Request>(
        &self,
        within: Duration,
        request: R,
    ) -> Result<Result<R::Reply, ApiError>, Late> {
        answered_within(within, self.call(request)).await
    }
}

pub(crate) async fn answered_at_once<T>(
    reply: impl Future<Output = Result<T, ApiError>>,
) -> Result<Result<T, ApiError>, Late> {
    answered_within(ANSWERED_WITHIN, reply).await
}

async fn answered_within<T>(
    within: Duration,
    reply: impl Future<Output = Result<T, ApiError>>,
) -> Result<Result<T, ApiError>, Late> {
    tokio::time::timeout(within, reply).await.map_err(|_| Late(within))
}
