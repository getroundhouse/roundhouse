//! Each connection delays automatic updates until it reports Idle or ends.

use std::time::Duration;

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    #[n(1)]
    InUse,
    #[n(2)]
    Idle,
}

#[must_use]
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityOutcome {
    #[n(1)]
    Applied,
}

struct ActivityUpdates;

impl rrpc::Domain for ActivityUpdates {
    type Key = ();

    const NAME: &'static str = "activity";
}

// The hub only changes a local count.
pub const RPC_TIMEOUT: Duration = Duration::from_secs(3);

#[rrpc::service]
pub trait Connection {
    /// Idle lets the hub consider updating itself. Shutdown checks the work still running.
    #[rpc(timeout = RPC_TIMEOUT, retry = never, ordering = ActivityUpdates(()))]
    fn set_activity(activity: Activity) -> Command<ActivityOutcome>;
}
