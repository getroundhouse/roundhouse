use std::net::IpAddr;
use std::time::Duration;

use tokio::io::AsyncReadExt as _;
use tokio::net::TcpStream;
use tokio::time::{Instant, timeout};
use tracing::info;

use crate::Hubs;
use crate::hello::Hello;
use crate::pass::pass;

/// A client sends its hello as soon as it connects, so one that takes longer than this is only holding a place.
const HELLO_WITHIN: Duration = Duration::from_secs(5);

/// Carries one client's connection to the hub it names, until either ends it. A client that names no hub is let go.
pub(crate) async fn carry(mut client: TcpStream, ip: IpAddr, hubs: &Hubs) {
    let accepted = Instant::now();
    let Ok(Some(hello)) = timeout(HELLO_WITHIN, Hello::read(&mut client)).await else { return };
    let Some((hub, key)) = hubs.find(&hello.hostname).await else { return };
    let bytes = match hubs.dial(key).await {
        Ok((_connection, to_hub, from_hub)) => {
            let (from_client, to_client) = client.split();
            pass((hello.bytes.chain(from_client), to_client), (from_hub, to_hub), accepted).await
        }
        // The line below then says so, with no bytes.
        Err(_) => 0,
    };
    // Kept for a week to prevent abuse, and it holds only what the hub's settings say it does.
    info!(name: "gateway.connection.ended", %ip, %hub, bytes, "Carried a connection");
}
