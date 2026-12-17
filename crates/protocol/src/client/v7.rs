//! Client 7 starts with an application call.

use crate::client_to_hub::{INITIAL_READ, OPEN};

pub struct ClientV7;

impl rrpc::Profile for ClientV7 {
    const WIRE: rrpc::Wire = rrpc::Wire::new("roundhouse/client/7", 8 << 20).zstd();
}

#[rrpc::protocol(
    profile = ClientV7,
    caller = rrpc::Side::Initiator,
    subscription_open_timeout = OPEN,
    subscription_read_timeout = INITIAL_READ,
)]
pub trait ClientToHub:
    crate::client::projects::Projects
    + crate::client::hub::Hub
    + crate::client::connection::Connection
    + crate::client::mcp_oauth::McpOAuth
{
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::ClientToHub;

    #[test]
    fn activity_is_ordered_and_never_replayed() {
        let method = ClientToHub::spec().method("Connection.set_activity").unwrap();
        assert_eq!(method.kind, rrpc::Kind::Command(rrpc::Retry::Never));
        assert_eq!(method.timeout, Some(Duration::from_secs(3)));
        assert!(method.ordered);
    }
}
