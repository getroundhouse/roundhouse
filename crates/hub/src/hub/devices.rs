//! Pairing devices, listing the clients the hub admits by their keys, and revoking them. The relay is reached only once
//! a device is paired or pairing.

use std::sync::Arc;

use protocol::client::pairing::{Invitation, PairedDevice, PairingId, Status};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::DeviceId;
use protocol::pairing::{Device, PairingCode, device_name_from};
use tokio::sync::{MutexGuard, watch};
use tokio::time::Instant;
use tracing::{info, warn};

use super::{Counted, Hub};
use crate::incoming::{ClientAccess, Endpoint};
use crate::remote::codes::Waiting;
use crate::remote::{DeviceLink, Revoke};
use crate::store::Store;

#[derive(Debug, thiserror::Error)]
pub(crate) enum PairingStartError {
    #[error(transparent)]
    Unauthorized(ApiError),
    #[error(transparent)]
    Prepare(ApiError),
}

// Goes at client protocol 8. The JSON caller gets the original error.
impl From<PairingStartError> for ApiError {
    fn from(error: PairingStartError) -> Self {
        match error {
            PairingStartError::Unauthorized(error) | PairingStartError::Prepare(error) => error,
        }
    }
}

fn unauthorized(message: &str) -> ApiError {
    ApiError::new(ErrorCode::Unauthorized, message)
}

impl Hub {
    /// At startup, a hub with a paired device reaches its relay, so the device finds it. One that can't says why in its
    /// log, and the clients on its machine are served all the same.
    pub(crate) async fn listen_if_paired(self: &Arc<Self>) {
        let _changing = self.remote.changing.lock().await;
        match self.blocking(Store::has_paired_devices).await {
            Ok(false) => {}
            Ok(true) => {
                self.incoming.restore_discovery().await;
                if let Err(e) = self.incoming.ensure_listening(Endpoint::Relayed).await {
                    warn!(
                        name: "device.not_listening",
                        error = %e,
                        "Not listening for paired devices on the endpoint with relays"
                    );
                }
            }
            Err(e) => {
                warn!(
                    name: "device.not_listening",
                    error = %e,
                    "Not listening for paired devices, because they couldn't be read"
                );
            }
        }
    }

    pub(crate) async fn pairing_start(&self, access: &ClientAccess) -> Result<Invitation, PairingStartError> {
        access.authorize().map_err(PairingStartError::Unauthorized)?;
        // Bound now if it isn't, so a device that pairs finds it, and before `changing` is taken, since reaching the
        // relay can take seconds, and every client that's admitted waits for that lock.
        let prepared = self.pairing_host.prepare().await;
        let _changing = self.remote.changing.lock().await;
        // Revocation can win while the endpoint is being prepared.
        access.authorize().map_err(PairingStartError::Unauthorized)?;
        let link = prepared.map_err(PairingStartError::Prepare)?;
        let id = PairingId::from(super::new_id());
        let life = self.remote.pairing_life;
        let expires_at_ms = self.now_ms().saturating_add(i64::try_from(life.as_millis()).unwrap_or(i64::MAX));
        self.remote.codes.lock().add(link.code.clone(), id.clone(), expires_at_ms, Instant::now(), life);
        Ok(Invitation { id, link, expires_at_ms })
    }

    pub(crate) fn pairing_status(&self, id: &PairingId) -> Option<(Status, Waiting)> {
        let mut waiting = self.remote.codes.lock().status(id)?;
        Some((waiting.current(Instant::now()), waiting))
    }

    // Goes at client protocol 8. Clients on 6 send the code and wait for one reply.
    pub(crate) async fn pairing_wait(&self, code: PairingCode) -> Result<Device, ApiError> {
        let waiting = self.remote.codes.lock().waiting(&code);
        if let Some(waiting) = waiting
            && let Status::Paired(device) = waiting.finish().await
        {
            return Ok(Device {
                id: device.id,
                name: device.name,
                paired_at_ms: device.paired_at_ms,
                last_seen_ms: device.paired_at_ms,
                connections: 0,
            });
        }
        Err(ApiError::new(ErrorCode::NotFound, "that pairing code has expired"))
    }

    /// The clients that paired and are still listed, which is what the owner chooses to keep or revoke. A client on the
    /// hub's machine that listed itself isn't here: it lists itself again as it connects, so revoking it would last no
    /// longer than that. The hub admits it all the same.
    pub(crate) async fn device_list(&self) -> Result<Vec<Device>, ApiError> {
        let listed = self.authorized_clients.read().await?;
        let times = self.blocking(Store::paired_times).await?;
        let now = self.now_ms();
        let mut devices: Vec<Device> = listed
            .into_iter()
            .filter_map(|listed| {
                let paired = times.get(&listed.key)?;
                Some(Device {
                    id: DeviceId::from(listed.key),
                    name: listed.name,
                    paired_at_ms: paired.paired_at_ms,
                    last_seen_ms: paired.last_seen_ms,
                    connections: 0,
                })
            })
            .collect();
        for device in &mut devices {
            device.connections = self.remote.connection_count(&device.id);
            if device.connections > 0 {
                device.last_seen_ms = now;
            }
        }
        Ok(devices)
    }

    pub(crate) async fn enroll_discovery(
        self: &Arc<Self>,
        connection: &connection_iroh::Connection,
        check: Option<[u8; 16]>,
        revoked: &watch::Receiver<bool>,
    ) -> bool {
        let changing = self.remote.changing.clone().lock_owned().await;
        // Revocation can win the lock after admission but before enrollment.
        if *revoked.borrow() {
            return false;
        }
        // An RPC timeout must not release the lock while the disk write can still undo a revocation.
        let (hub, connection) = (self.clone(), connection.clone());
        tokio::spawn(async move {
            let _changing = changing;
            let _count = Counted::request(&hub);
            hub.incoming.enroll(&connection, check).await
        })
        .await
        .unwrap_or(false)
    }

    /// Takes the device off the list, and closes every connection it has open at once.
    pub(crate) async fn device_revoke(&self, id: DeviceId) -> Result<(), ApiError> {
        let _changing = self.remote.changing.lock().await;
        let key = id.as_str().to_string();
        let unlisted = self.authorized_clients.remove(key).await?;
        // Don't keep sessions alive during cleanup. A device revoking itself can lose the reply.
        self.remote.close_all(&id);
        self.incoming.forget_discovery(id.as_str()).await;
        let forgetting = id.as_str().to_string();
        let noted = self.blocking(move |store| store.remove_paired_device(&forgetting)).await;
        if unlisted || matches!(noted, Ok(true)) {
            info!(name: "device.revoked", device = %id, "Revoked a device");
        }
        noted?;
        Ok(())
    }

    /// A device that's pairing over iroh, with the code from a pairing link: lists the key its connection proved, under
    /// the name it gave, and notes when. The code works once, and until it expires. The device is the key the handshake
    /// proved, which is all the request holds to name it, and no hello says otherwise.
    pub(crate) async fn pair_by_key(
        &self,
        code: &PairingCode,
        device_name: &str,
        key: &str,
        connection: Option<&connection_iroh::Connection>,
    ) -> Result<(PairedDevice, bool), ApiError> {
        let name = device_name_from(device_name)?.to_string();
        let _changing = self.claim(code).await?;
        let now = match self.list_paired(key, &name).await {
            Ok(now) => now,
            Err(e) => {
                // Nothing was listed, so the code works again, and whoever waits on it keeps waiting.
                self.remote.codes.lock().release(code);
                return Err(e);
            }
        };
        let discovery = match connection {
            Some(connection) => self.incoming.enroll(connection, None).await,
            None => false,
        };
        let device = PairedDevice { id: key.into(), name, paired_at_ms: now };
        info!(name: "device.paired", device = %device.id, "Paired a device by its key");
        self.remote.codes.lock().paired(code, device.clone());
        Ok((device, discovery))
    }

    /// Notes that `key` paired, and then lists it under `name`, which is what admits it, so a key is listed only once
    /// the rest is kept. Returns when it paired.
    async fn list_paired(&self, key: &str, name: &str) -> Result<i64, ApiError> {
        let (now, paired) = (self.now_ms(), key.to_string());
        self.blocking(move |store| store.add_paired_device(&paired, now)).await?;
        let (listed, as_name) = (key.to_string(), name.to_string());
        self.authorized_clients.set_name(listed, as_name).await?;
        Ok(now)
    }

    /// Takes the pairing code for one device, if it's live, holding `changing` for as long as the guard is.
    async fn claim(&self, code: &PairingCode) -> Result<MutexGuard<'_, ()>, ApiError> {
        let wrong_code =
            || unauthorized("that pairing code is wrong, used or expired. Make a new one on the hub's machine");
        // Checked before waiting on anything, so a connection with a wrong code holds up nobody.
        if !self.remote.codes.lock().is_live(code, Instant::now()) {
            return Err(wrong_code());
        }
        let changing = self.remote.changing.lock().await;
        if !self.remote.codes.lock().claim(code, Instant::now()) {
            return Err(wrong_code());
        }
        Ok(changing)
    }

    /// A client whose key the handshake found on the list, and which has opened its stream: notes its connection as the
    /// device its key names, under the name it's listed under, so revoking it closes the connection. A key that was
    /// taken off the list since the handshake is refused. Revoking holds `changing` while it takes a key off and closes
    /// what's noted, so a connection is either refused here or noted before the revoke looks for it.
    pub(crate) async fn admit_listed(&self, key: &str) -> Result<(DeviceLink, Revoke), ApiError> {
        let _changing = self.remote.changing.lock().await;
        let listed = key.to_string();
        let name =
            self.authorized_clients.name_of(listed).await?.ok_or_else(|| {
                unauthorized("this client's key isn't on the hub's list, or was revoked. Pair it again")
            })?;
        let device = Device { id: key.into(), name, paired_at_ms: 0, last_seen_ms: 0, connections: 0 };
        let revoke: Revoke = Arc::new(watch::Sender::new(false));
        Ok((self.remote.connected(&device, &revoke), revoke))
    }

    pub(crate) async fn device_disconnected(&self, link: &DeviceLink) {
        self.remote.disconnected(link);
        let (id, now) = (link.device_id.clone(), self.now_ms());
        let seen = self.blocking(move |store| store.paired_device_seen(id.as_str(), now)).await;
        if let Err(e) = seen {
            warn!(
                name: "device.last_seen_unkept",
                device = %link.device_id,
                error = %e,
                "Couldn't note when a device was last seen"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn revocation_during_preparation_leaves_no_invitation() {
        let hub = Hub::in_memory(crate::hub::doubles::in_memory_hub(crate::clock::Clock::fixed(10_000))).await.unwrap();
        let (revoke, revoked) = watch::channel(false);
        let access = ClientAccess { key: "desktop".into(), revoked };
        let changing = hub.remote.changing.lock().await;
        let mut opening = std::pin::pin!(hub.pairing_start(&access));
        assert!(opening.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());

        revoke.send_replace(true);
        drop(changing);

        let result = opening.await;
        assert!(hub.remote.codes.lock().is_empty());
        assert!(matches!(result, Err(PairingStartError::Unauthorized(_))));
    }

    #[test]
    fn a_device_name_is_trimmed_and_has_no_control_or_format_characters() {
        assert_eq!(device_name_from("  Ada’s iPhone ").unwrap(), "Ada’s iPhone");
        assert_eq!(device_name_from("Ada’s 📱 Pro").unwrap(), "Ada’s 📱 Pro");
        let controls = ["", "   ", "\u{1b}[2J\u{1b}[Hhub", "two\nlines", "bell\u{7}", "csi\u{9b}2J"];
        // A right-to-left override, a zero-width space, joiner and no-break space, and a soft hyphen.
        let formats = ["Ada\u{202e}enohp", "Ad\u{200b}a", "Ad\u{200d}a", "\u{feff}Ada", "A\u{ad}da"];
        for refused in controls.into_iter().chain(formats) {
            let error = device_name_from(refused).map(drop).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidRequest, "{refused:?}");
        }
        assert!(device_name_from(&"x".repeat(protocol::pairing::MAX_DEVICE_NAME_CHARS + 1)).is_err());
    }
}
