use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::task::JoinSet;
use tracing::warn;

use crate::Hubs;
use crate::carry::carry;
use crate::places::Places;

/// How long it waits after failing to accept a connection, such as with no file descriptors left, so it doesn't spin
/// until some close.
const AFTER_A_FAILURE: Duration = Duration::from_millis(100);

/// Carries each connection `listener` accepts. Dropping the future cuts them all.
#[expect(clippy::disallowed_methods, reason = "a failure to accept lasts until something else closes, so it's paced")]
pub async fn serve(listener: TcpListener, hubs: Arc<Hubs>) -> Infallible {
    let places = Places::default();
    let mut carrying = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((client, from)) => {
                    let ip = from.ip().to_canonical();
                    let Some(place) = places.take(ip) else { continue };
                    let hubs = hubs.clone();
                    carrying.spawn(async move {
                        carry(client, ip, &hubs).await;
                        drop(place);
                    });
                }
                Err(error) => {
                    warn!(name: "gateway.accept.failed", %error, "Couldn't accept a connection");
                    tokio::time::sleep(AFTER_A_FAILURE).await;
                }
            },
            Some(_) = carrying.join_next() => {}
        }
    }
}
