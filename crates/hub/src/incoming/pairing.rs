//! A pairing connection can only present a code for its own authenticated key.

use std::sync::Arc;
use std::time::Duration;

use connection_iroh::Connection;
use protocol::client::Outcome;
use protocol::dialing::{DevicePaired, PairRequest};
use tracing::warn;

use super::routing::CLOSED_WITHIN;
use crate::hub::Hub;

/// How long a device that's pairing has, from connecting, to say its code and be answered.
const PAIR_WITHIN: Duration = Duration::from_secs(10);

/// Lists the key a device's connection proved, if the pairing code it says is live. The code alone admits it: its key
/// is on no list yet, and this is the only ALPN the endpoint takes for such a key.
pub(super) async fn pair(hub: Arc<Hub>, connection: Connection) {
    let key = connection_iroh::remote_key(&connection);
    // Held until it's answered, so connections that never say a code can't use up the hub's descriptors.
    let Ok(_unproven) = hub.remote.pairing.clone().try_acquire_owned() else {
        connection.close(0u32.into(), b"too many are pairing");
        return;
    };
    // The time allowed limits only what a device that never says its code can hold up, which is reading its request.
    // Once it has one, pairing it is all or nothing, so a device that's listed is never told it wasn't, because of a
    // clock.
    let asked = tokio::time::timeout(PAIR_WITHIN, async {
        let (send, mut recv) = connection.accept_bi().await.map_err(|e| e.to_string())?;
        let request: PairRequest = connection_iroh::read_frame(&mut recv).await.map_err(|e| e.to_string())?;
        Ok::<_, String>((send, request))
    })
    .await;
    match asked {
        Ok(Ok((mut send, request))) => {
            let outcome = match hub
                .pair_by_key(&request.code, &request.device_name, &key, request.discovery.then_some(&connection))
                .await
            {
                Ok((device, discovery)) => Outcome::Response(DevicePaired { discovery, device_id: device.id }),
                Err(refused) => Outcome::Error(refused),
            };
            let answered = tokio::time::timeout(PAIR_WITHIN, async {
                connection_iroh::write_frame(&mut send, &outcome).await.map_err(|e| e.to_string())?;
                let _ = send.finish();
                // So the device reads the answer before the connection closes.
                let _ = tokio::time::timeout(CLOSED_WITHIN, send.stopped()).await;
                Ok::<_, String>(())
            })
            .await;
            if !matches!(answered, Ok(Ok(()))) {
                warn!(name: "device.pairing_unanswered", "A device that paired wasn't told so");
            }
        }
        Ok(Err(e)) => warn!(name: "device.pairing_failed", error = %e, "A device's pairing didn't finish"),
        Err(_) => warn!(name: "device.pairing_late", "A device said no code within the time allowed"),
    }
    connection.close(0u32.into(), b"done");
}
