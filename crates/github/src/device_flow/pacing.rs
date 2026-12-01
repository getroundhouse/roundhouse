use std::time::Duration;

use protocol::client::ApiError;
use tokio::time::Instant;
use tracing::{info, warn};

use super::super::client::within;
use super::approval::Approval;

/// As GitHub's docs give, for a `slow_down` that says no interval.
const SLOWER_BY: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub(super) enum Asked {
    Again,
    /// Waits between asks as long as `interval` says, or when it's `None`, [`SLOWER_BY`] longer than before.
    SlowDown {
        interval: Option<Duration>,
    },
    Done(Approval),
}

/// An ask that fails is asked again. No ask starts once the code has ended, but one started just before can run on for
/// [`ASK_WITHIN`](super::super::ASK_WITHIN). Dropping the future stops asking.
#[expect(
    clippy::disallowed_methods,
    reason = "the interval GitHub has the hub leave between asks after a sign-in's token"
)]
pub(super) async fn paced<F>(interval: Duration, least: Duration, ends: Instant, mut ask: impl FnMut() -> F) -> Approval
where
    F: Future<Output = Result<Asked, ApiError>>,
{
    let mut interval = interval.max(least);
    loop {
        let next = Instant::now() + interval;
        if next >= ends {
            return Approval::Ended;
        }
        tokio::time::sleep_until(next).await;
        match within(ask()).await {
            Ok(Asked::Done(approval)) => return approval,
            Ok(Asked::Again) => {}
            Ok(Asked::SlowDown { interval: said }) => {
                interval = said.unwrap_or(interval + SLOWER_BY).max(least);
                info!(
                    name: "github.sign_in_slowed",
                    seconds = interval.as_secs(),
                    "GitHub asked the hub to ask after a sign-in less often"
                );
            }
            Err(e) => {
                warn!(
                    name: "github.sign_in_unasked",
                    error = e.message,
                    "Couldn't ask GitHub after a sign-in's token, so it's asked again"
                );
            }
        }
    }
}
