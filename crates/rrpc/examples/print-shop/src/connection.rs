use rrpc::{Profile, Wire};
use rrpc_iroh::Iroh;
use rrpc_runtime::{Connection, ConnectionBuilder};

/// Both ends of the shop can read compressed frames. Each end decides whether to send them.
pub struct PrintShop;

impl Profile for PrintShop {
    const WIRE: Wire = Wire::new("print-shop/2", 8 << 20).zstd();
}

pub const ALPN: &[u8] = rrpc::protocol_id::<PrintShop>().as_bytes();

/// The host has already authorized the other endpoint. Attach the services it may call before starting.
pub fn connection(raw: iroh::endpoint::Connection) -> ConnectionBuilder<PrintShop> {
    Connection::<PrintShop>::builder(Iroh::new(raw))
}
