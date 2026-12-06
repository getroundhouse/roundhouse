//! Pairing devices, listing the clients the hub admits by their keys, and revoking them. The relay is reached only once a
//! device is paired or pairing.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::DeviceId;
use protocol::pairing::{Device, Pairing, PairingCode, PairingLink, device_name_from};
use tokio::sync::{MutexGuard, watch};
use tracing::{info, warn};

use super::Hub;
use crate::error::internal;
use crate::remote::codes::Waiting;
use crate::remote::machine::this_machine_name;
use crate::remote::{DeviceLink, Revoke, random_text};
use crate::store::{Store, now_ms};
use crate::worker_dial::Endpoint;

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
                if let Err(e) = self.dial.listen(Endpoint::Relayed).await {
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

    pub(crate) async fn pairing_start(self: &Arc<Self>) -> Result<Pairing, ApiError> {
        let name = tokio::task::spawn_blocking(this_machine_name).await.map_err(|e| internal(e.to_string()))?;
        let code = PairingCode::from(random_text::<16>()?);
        // Bound now if it isn't, so a device that pairs finds it, and before `changing` is taken, since reaching the
        // relay can take seconds, and every client that's admitted waits for that lock.
        let hub = self.dial.listen(Endpoint::Relayed).await?.address().await;
        let _changing = self.remote.changing.lock().await;
        let life = self.remote.pairing_life;
        self.remote.codes.lock().add(code.clone(), Instant::now(), life);
        let link = PairingLink {
            hub_name: name,
            hub_key: hub.key,
            direct: if hub.relay.is_none() { hub.direct } else { Vec::new() },
            relay: hub.relay,
            code: code.clone(),
        };
        let expires_at_ms = now_ms().saturating_add(i64::try_from(life.as_millis()).unwrap_or(i64::MAX));
        Ok(Pairing { link, code, expires_at_ms })
    }

    pub(crate) async fn pairing_wait(&self, code: PairingCode) -> Result<Device, ApiError> {
        loop {
            // Listening before looking, so a device that pairs in between still wakes this.
            let paired = self.remote.paired.notified();
            tokio::pin!(paired);
            paired.as_mut().enable();
            let waiting = self.remote.codes.lock().waiting(&code, Instant::now());
            match waiting {
                Waiting::Paired(device) => return Ok(device),
                Waiting::Gone => return Err(ApiError::new(ErrorCode::NotFound, "that pairing code has expired")),
                Waiting::Until(expires_at) => {
                    let _ = tokio::time::timeout_at(expires_at.into(), paired).await;
                }
            }
        }
    }

    /// The clients that paired and are still listed, which is what the owner chooses to keep or revoke. A client on the
    /// hub's machine that listed itself isn't here: it lists itself again as it connects, so revoking it would last no
    /// longer than that. The hub admits it all the same.
    pub(crate) async fn device_list(&self) -> Result<Vec<Device>, ApiError> {
        let listed = self.on_the_list(dialing::client_list::read).await?;
        let times = self.blocking(Store::paired_times).await?;
        let now = now_ms();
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

    /// Takes the device off the list, and closes every connection it has open at once.
    pub(crate) async fn device_revoke(&self, id: DeviceId) -> Result<(), ApiError> {
        let _changing = self.remote.changing.lock().await;
        let key = id.as_str().to_string();
        let unlisted = self.on_the_list(move |list| dialing::client_list::remove(list, &key)).await?;
        let forgetting = id.as_str().to_string();
        let noted = self.blocking(move |store| store.remove_paired_device(&forgetting)).await;
        if unlisted || matches!(noted, Ok(true)) {
            info!(name: "device.revoked", device = %id, "Revoked a device");
        }
        // Once the key is off the list, whether or not the store says so, so a connection it has can't outlast it. Nothing
        // between this and the answer but what has to be, since a client that revokes the key it's connected by is closed
        // with the rest, and hears the answer only if it's sent first.
        self.remote.close_all(&id);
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
    ) -> Result<Device, ApiError> {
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
        let device = Device { id: key.into(), name, paired_at_ms: now, last_seen_ms: now, connections: 0 };
        info!(name: "device.paired", device = %device.id, "Paired a device by its key");
        self.remote.codes.lock().paired(code, device.clone());
        self.remote.paired.notify_waiters();
        Ok(device)
    }

    /// Notes that `key` paired, and then lists it under `name`, which is what admits it, so a key is listed only once the
    /// rest is kept. Returns when it paired.
    async fn list_paired(&self, key: &str, name: &str) -> Result<i64, ApiError> {
        let (now, paired) = (now_ms(), key.to_string());
        self.blocking(move |store| store.add_paired_device(&paired, now)).await?;
        let (listed, as_name) = (key.to_string(), name.to_string());
        self.on_the_list(move |list| dialing::client_list::set_name(list, &listed, &as_name)).await?;
        Ok(now)
    }

    /// Runs `work` on the file that lists the clients the hub admits, aside from the runtime.
    async fn on_the_list<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Path) -> Result<T, dialing::DialError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let list = self.dial.client_list().to_path_buf();
        tokio::task::spawn_blocking(move || work(&list))
            .await
            .map_err(|e| internal(e.to_string()))?
            .map_err(|e| internal(e.to_string()))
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
        let name = self
            .on_the_list(move |list| dialing::client_list::name_of(list, &listed))
            .await?
            .ok_or_else(|| unauthorized("this client's key isn't on the hub's list, or was revoked. Pair it again"))?;
        let device = Device { id: key.into(), name, paired_at_ms: 0, last_seen_ms: 0, connections: 0 };
        let revoke: Revoke = Arc::new(watch::Sender::new(false));
        Ok((self.remote.connected(&device, &revoke), revoke))
    }

    pub(crate) async fn device_disconnected(&self, link: &DeviceLink) {
        self.remote.disconnected(link);
        let (id, now) = (link.device_id.clone(), now_ms());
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
    use crate::hub::tests::hub_in;

    #[spec_link::spec("hubs.md", "you-pair-a-device-with-your-hub-by-opening-a-link-that-works-once")]
    #[tokio::test]
    async fn a_pairing_link_works_for_ten_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());

        let before = now_ms();
        let pairing = hub.pairing_start().await.unwrap();

        let life = pairing.expires_at_ms - before;
        assert!((600_000..600_000 + 5_000).contains(&life), "the link works for {life} ms");
    }

    /// The relay is how a device on another machine finds the hub, so a hub with none paired reaches it only once it
    /// makes a link that names it.
    #[tokio::test]
    async fn a_hub_reaches_its_relay_as_it_starts_only_with_a_device_paired_and_otherwise_once_it_makes_a_link() {
        let (dir, paired_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (hub, paired) = (hub_in(dir.path()), hub_in(paired_dir.path()));
        paired.blocking(|store| store.add_paired_device("a-device", 1)).await.unwrap();

        hub.listen_if_paired().await;
        paired.listen_if_paired().await;
        let unpaired_at_start = hub.dial.is_bound(Endpoint::Relayed);
        hub.pairing_start().await.unwrap();

        assert!(!unpaired_at_start, "a hub with no device reached its relay as it started");
        assert!(hub.dial.is_bound(Endpoint::Relayed), "making a link didn't reach the relay it names");
        assert!(paired.dial.is_bound(Endpoint::Relayed), "a hub with a device didn't reach its relay as it started");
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
