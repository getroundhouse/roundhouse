//! A worker that dials its hub, and dials again whenever the connection drops, as
//! `docs/decisions/workers-dial-the-hub.md` says.

use std::io;
use std::ops::ControlFlow;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::Instant;
use tracing::{info, warn};
use worker_endpoint::DialError;

use super::connection::{self, Ended};
use super::{Config, Worker};

const FIRST_PAUSE: Duration = Duration::from_millis(100);
/// Short enough that a worker whose hub has restarted dials the new one well within the 5 s a starting hub waits for
/// the workers an earlier hub left.
const LONGEST_PAUSE: Duration = Duration::from_secs(1);

pub enum DialFailed {
    /// The hub can't be reached now, which may pass, so the worker dials again.
    Unreachable(String),
    /// The hub refused this worker, such as for a ticket that's been used, so dialing again won't help.
    Refused(String),
}

impl From<DialError> for DialFailed {
    fn from(error: DialError) -> Self {
        match error {
            DialError::Refused(why) => Self::Refused(why),
            DialError::Transport(_) | DialError::OtherHub { .. } => Self::Unreachable(error.to_string()),
        }
    }
}

/// Dials again whenever a connection drops without the hub asking the worker to stop, until it's refused, or has had
/// no hub for `idle_limit`, or `stops_with` returns while it has none. The caller holds the instance's claim.
pub async fn serve_dialing<D, F, R, W>(
    dial: D,
    config: Config,
    idle_limit: Duration,
    stops_with: impl Future<Output = ()>,
) -> io::Result<()>
where
    D: FnMut() -> F,
    F: Future<Output = Result<(R, W, Option<connection_iroh::Connection>), DialFailed>>,
    R: AsyncRead + Send + Unpin + 'static,
    W: AsyncWrite + Send + Unpin + 'static,
{
    let worker = &Worker::new(config);
    let serve = |(reader, writer, dialed)| async move {
        let closing = connection::serve(worker, reader, writer, None, dialed).await;
        if closing.ended == Ended::Stop {
            return Ok(ControlFlow::Break(closing));
        }
        without_hub(worker).await;
        closing.abandon();
        Ok(ControlFlow::Continue(()))
    };
    let (last, result) = match run(dial, idle_limit, stops_with, serve).await {
        Ok(last) => (last, Ok(())),
        Err(error) => (None, Err(error)),
    };
    worker.stop(last).await;
    result
}

#[expect(clippy::disallowed_methods, reason = "the pause between dials that failed, which grows")]
pub(super) async fn run<L, F, S, T>(
    mut dial: impl FnMut() -> F,
    idle_limit: Duration,
    stops_with: impl Future<Output = ()>,
    mut serve: impl FnMut(L) -> S,
) -> io::Result<Option<T>>
where
    F: Future<Output = Result<L, DialFailed>>,
    S: Future<Output = io::Result<ControlFlow<T>>>,
{
    let mut stops_with = std::pin::pin!(stops_with);
    let (mut alone_since, mut pause) = (Instant::now(), FIRST_PAUSE);
    loop {
        let remaining = idle_limit.saturating_sub(alone_since.elapsed());
        if remaining.is_zero() {
            info!(name: "hub.none_reached", idle_limit = ?idle_limit, "No hub has been reached in a while, so agents are stopped");
            return Ok(None);
        }
        let dialed = tokio::select! {
            dialed = tokio::time::timeout(remaining, dial()) => dialed,
            // A hub that's connected stops with the same, and stops the worker as it does.
            () = &mut stops_with => {
                info!(name: "worker.stops_with_gone", "What this worker stops with has gone, so agents are stopped");
                return Ok(None);
            }
        };
        match dialed {
            Ok(Ok(link)) => {
                pause = FIRST_PAUSE;
                if let ControlFlow::Break(last) = serve(link).await? {
                    return Ok(Some(last));
                }
                info!(name: "hub.dropped", "The connection to the hub dropped, so the worker dials it again");
                alone_since = Instant::now();
            }
            Ok(Err(DialFailed::Refused(why))) => {
                let why = format!("the hub refused this worker: {why}");
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, why));
            }
            Ok(Err(DialFailed::Unreachable(why))) => {
                warn!(name: "hub.unreachable", error = why, "Couldn't reach the hub, so the worker dials it again");
                tokio::time::sleep(pause).await;
                pause = (pause * 2).min(LONGEST_PAUSE);
            }
            Err(_) => {}
        }
    }
}

pub(super) async fn without_hub(worker: &Worker) {
    worker.state.outbox.detach().await;
    worker.state.watches.lock().stop_all_changes();
}
