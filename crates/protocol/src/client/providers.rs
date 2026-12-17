//! Testing a configured machine provider reads its current connection without saving an edit.

use std::time::Duration;

use crate::model::ProviderName;

#[must_use]
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestOutcome {
    #[n(1)]
    Reachable,
    #[n(2)]
    Missing,
    #[n(3)]
    EnvironmentUnavailable,
    #[n(4)]
    InventoryUnavailable,
}

// One budget covers contacting the provider and reading its inventory.
pub const EXTERNAL_TIMEOUT: Duration = Duration::from_secs(15);

#[rrpc::service]
pub trait Providers {
    /// Use the configured connection's stable key, even after its display name changes.
    /// A timeout leaves reachability unknown.
    #[rpc(timeout = EXTERNAL_TIMEOUT, retry = safe)]
    fn test(provider: ProviderName) -> Query<TestOutcome>;
}
