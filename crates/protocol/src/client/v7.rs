//! Client 7 starts with an application call. Only test endpoints offer it while its services are incomplete.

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
    crate::client::projects::Projects + crate::client::hub::Hub + crate::client::mcp_oauth::McpOAuth
{
}
