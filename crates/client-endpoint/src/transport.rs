use std::time::Duration;

use iroh::endpoint::{IdleTimeout, QuicTransportConfig};

use crate::DialError;

/// How often a worker that dials with no relay makes sure its connection is still there when nothing else crosses it,
/// at most.
const KEEP_ALIVE_EVERY: Duration = Duration::from_secs(1);

/// How a connection with no relay behaves, which a hub that's killed can't end: it's kept alive, and given up on once
/// the hub has said nothing for `idle_within`. It's kept alive at least three times within that, so one late packet
/// doesn't end it.
pub fn no_relay_transport(idle_within: Duration) -> Result<QuicTransportConfig, DialError> {
    let idle = IdleTimeout::try_from(idle_within).map_err(|e| DialError::Bind(e.to_string()))?;
    let keep_alive = KEEP_ALIVE_EVERY.min(idle_within / 3);
    Ok(QuicTransportConfig::builder().keep_alive_interval(keep_alive).max_idle_timeout(Some(idle)).build())
}
