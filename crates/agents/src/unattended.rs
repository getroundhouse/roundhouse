use tokio::task::JoinHandle;
use tokio::time::{Instant, timeout_at};
use tracing::Instrument as _;

use crate::AgentError;

/// Takes `work` as far as it goes at once. A task finishes what's left, given back as the error, so a caller that stops
/// waiting can't cut it short. `work` has to end by itself once the process or its reader has gone.
pub(crate) async fn begin<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
) -> Result<T, JoinHandle<T>> {
    let mut work = Box::pin(work);
    tokio::select! {
        biased;
        done = &mut work => Ok(done),
        () = std::future::ready(()) => Err(tokio::spawn(work.in_current_span())),
    }
}

/// Waits for `work` until `by`. It goes on after that, as [`begin`] says.
pub(crate) async fn within<T: Send + 'static>(
    by: Instant,
    work: impl Future<Output = Result<T, AgentError>> + Send + 'static,
) -> Result<T, AgentError> {
    match begin(work).await {
        Ok(done) => done,
        Err(rest) => match timeout_at(by, rest).await {
            Ok(done) => done.unwrap_or_else(|failed| Err(AgentError::Write(failed.into()))),
            Err(_) => Err(AgentError::NoAnswer),
        },
    }
}

/// Waits for all of `work`. It goes on if this is dropped, as [`begin`] says.
pub(crate) async fn whole<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> T {
    match begin(work).await {
        Ok(done) => done,
        Err(rest) => rest.await.unwrap_or_else(|failed| std::panic::resume_unwind(failed.into_panic())),
    }
}
