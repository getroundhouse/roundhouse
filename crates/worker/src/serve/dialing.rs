//! A worker that dials its hub, and dials again whenever the connection drops, as
//! `docs/decisions/workers-dial-the-hub.md` says.

use std::io;
use std::ops::ControlFlow;
use std::time::Duration;

use tokio::time::Instant;
use tracing::{info, warn};
use worker_endpoint::DialError;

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

/// Dials again whenever a connection drops without `serve` saying it was the last, until it's refused, or has had no
/// hub for `idle_limit`, or `stops_with` returns while it has none.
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

#[cfg(test)]
mod tests {
    use std::future::{pending, ready};

    use super::*;

    const IDLE: Duration = Duration::from_mins(10);

    fn unreachable() -> Result<&'static str, DialFailed> {
        Err(DialFailed::Unreachable("nobody's there".into()))
    }

    #[tokio::test(start_paused = true)]
    async fn only_time_without_a_hub_counts_and_a_dial_that_hangs_counts_too() {
        let (started, mut dials) = (Instant::now(), 0);
        let dial = || {
            dials += 1;
            let nth = dials;
            async move {
                if nth == 2 {
                    Ok("a hub")
                } else if nth < 5 {
                    unreachable()
                } else {
                    pending().await
                }
            }
        };
        let serve = async |_| {
            tokio::time::advance(IDLE * 2).await;
            Ok(ControlFlow::<()>::Continue(()))
        };

        let ended = run(dial, IDLE, pending(), serve).await.unwrap();

        assert_eq!(ended, None);
        assert_eq!((dials, started.elapsed().as_secs()), (5, (IDLE * 3).as_secs()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusal_and_the_last_connection_end_the_dialing() {
        let refused = || ready(Err::<(), _>(DialFailed::Refused("the ticket has been used".into())));
        let refused = run(refused, IDLE, pending(), async |()| Ok(ControlFlow::<()>::Continue(()))).await;
        let last = run(|| ready(Ok(7)), IDLE, pending(), async |hub| Ok(ControlFlow::Break(hub))).await;

        let refused = refused.unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        assert!(refused.to_string().contains("the ticket has been used"), "{refused}");
        assert_eq!(last.unwrap(), Some(7));
    }
}
