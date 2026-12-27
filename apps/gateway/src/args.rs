use std::net::SocketAddr;

use connection_iroh::RelayUrl;

/// Carries HTTPS to hubs at their public names, without decrypting it.
#[derive(clap::Parser, Debug)]
#[command(name = "roundhouse-gateway")]
pub struct Args {
    /// The address and port to accept connections on.
    #[arg(long, default_value = "[::]:443")]
    pub(crate) listen: SocketAddr,
    /// The domain hubs' names are under.
    #[arg(long)]
    pub(crate) domain: String,
    /// The relay hubs are reached through.
    #[arg(long)]
    pub(crate) relay: RelayUrl,
}
