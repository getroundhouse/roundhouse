use std::sync::Arc;
use std::time::Duration;

use fetching::{FetchError, Fetcher};
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep};

/// Longer than the gateway takes to dial a hub.
const ANSWERED_WITHIN: Duration = Duration::from_secs(10);

/// How long the hub keeps asking before it says its address isn't answering. An entrance that has just opened takes a
/// moment to reach its relay.
const THROUGH_WITHIN: Duration = Duration::from_secs(20);
const BETWEEN: Duration = Duration::from_secs(2);

/// How long new DNS records take to reach every one of the domain's servers, which was 4 seconds when measured, and
/// some more. A resolver that's asked for them sooner can remember for a minute that they aren't there.
const IN_DNS_WITHIN: Duration = Duration::from_secs(10);

type Ask = dyn Fn(&str) -> Result<(), String> + Send + Sync;

/// Requests the hub's address as anyone would, through DNS, the gateway and the relay.
#[derive(Clone)]
pub(crate) struct Check {
    ask: Arc<Ask>,
    within: Duration,
    /// How long to leave the address alone once it has new DNS records.
    pub(crate) in_dns_within: Duration,
}

impl Check {
    pub(crate) fn over_the_internet() -> Self {
        let fetcher = Fetcher::new(ANSWERED_WITHIN);
        Self::over(move |hostname| match fetcher.bytes(&format!("https://{hostname}/"), 64 * 1024) {
            // Only this hub has a certificate for its name, so any answer is the hub's.
            Ok(_) | Err(FetchError::Status { .. }) => Ok(()),
            Err(error) => Err(error.to_string()),
        })
    }

    pub(crate) fn over(ask: impl Fn(&str) -> Result<(), String> + Send + Sync + 'static) -> Self {
        Self { ask: Arc::new(ask), within: THROUGH_WITHIN, in_dns_within: IN_DNS_WITHIN }
    }

    /// Asks once, with no wait before.
    #[cfg(test)]
    pub(crate) fn once(ask: impl Fn(&str) -> Result<(), String> + Send + Sync + 'static) -> Self {
        Self { within: Duration::ZERO, in_dns_within: Duration::ZERO, ..Self::over(ask) }
    }

    #[expect(clippy::disallowed_methods, reason = "the pace the hub asks at until its address answers")]
    pub(crate) async fn gets_through(&self, hostname: &str) -> Result<(), String> {
        let until = Instant::now() + self.within;
        loop {
            let (ask, hostname) = (self.ask.clone(), hostname.to_owned());
            let asked = spawn_blocking(move || ask(&hostname)).await;
            let Err(why) = asked.unwrap_or_else(|stopped| Err(stopped.to_string())) else { return Ok(()) };
            if Instant::now() + BETWEEN >= until {
                return Err(why);
            }
            sleep(BETWEEN).await;
        }
    }
}
