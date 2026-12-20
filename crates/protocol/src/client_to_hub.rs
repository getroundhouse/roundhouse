use std::time::Duration;

// Short local calls read memory or wait for the hub’s local writer.
pub const RPC_TIMEOUT: Duration = Duration::from_secs(3);

// Allow two seconds after registration for the remaining pages of an interactive read.
pub(crate) const OPEN: Duration = Duration::from_secs(3);
pub const INITIAL_READ: Duration = Duration::from_secs(5);
