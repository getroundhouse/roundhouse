//! The hub listens on the network only while a device could connect.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::DeviceId;
use protocol::pairing::{Device, DeviceToken, Pairing, PairingCode, PairingLink, device_name_from};
use tokio::sync::{MutexGuard, watch};
use tracing::{info, warn};

use super::{Hub, new_id};
use crate::error::internal;
use crate::remote::codes::Waiting;
use crate::remote::machine::this_machine;
use crate::remote::{DeviceLink, Revoke, random_text};
use crate::store::{Store, TokenHash, now_ms};
use crate::worker_dial::Endpoint;

fn unauthorized(message: &str) -> ApiError {
    ApiError::new(ErrorCode::Unauthorized, message)
}

impl Hub {
    /// At startup, a hub with paired devices listens for them, on the endpoint with relays, and, while a device that
    /// paired with a token can still connect, over TLS. One that can't says why in its log, and the socket still works.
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
        match self.blocking(Store::has_devices).await {
            Ok(false) => {}
            Ok(true) => {
                if let Err(e) = self.remote.listen(self).await {
                    warn!(
                        name: "device.not_listening",
                        error = %e,
                        "Not listening for paired devices, since the port couldn't be opened"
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

    #[expect(clippy::disallowed_methods, reason = "a pairing code's life, after which it's let go")]
    pub(crate) async fn pairing_start(self: &Arc<Self>) -> Result<Pairing, ApiError> {
        let machine = tokio::task::spawn_blocking(this_machine).await.map_err(|e| internal(e.to_string()))?;
        let hosts = self.remote.hosts(machine.hosts);
        if hosts.is_empty() {
            return Err(ApiError::new(ErrorCode::Conflict, "this machine has no address a phone could reach"));
        }
        let code = PairingCode::from(random_text::<16>()?);
        // Bound now if it isn't, so a device that pairs finds it, and before `changing` is taken, since reaching the
        // relay can take seconds, and every client that's admitted waits for that lock.
        let hub = self.dial.listen(Endpoint::Relayed).await?.address().await;
        let _changing = self.remote.changing.lock().await;
        let port = self.remote.listen(self).await?;
        let fingerprint = self.remote.fingerprint().await?;
        let life = self.remote.pairing_life;
        let expires_at = self.remote.codes.lock().add(code.clone(), Instant::now(), life);
        let this = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep_until(expires_at.into()).await;
            this.codes_expired().await;
        });
        let link = PairingLink {
            hub_name: machine.name,
            hub_key: Some(hub.key),
            direct: if hub.relay.is_none() { hub.direct } else { Vec::new() },
            relay: hub.relay,
            hosts: hosts.iter().map(|host| format!("{host}:{port}")).collect(),
            fingerprint,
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

    /// The clients that paired and are still listed, and each device that paired with a token, which is what the owner
    /// chooses to keep or revoke. A client on the hub's machine that listed itself isn't here: it lists itself again as it
    /// connects, so revoking it would last no longer than that. The hub admits it all the same.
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
        devices.extend(self.blocking(Store::list_devices).await?);
        for device in &mut devices {
            device.connections = self.remote.connection_count(&device.id);
            if device.connections > 0 {
                device.last_seen_ms = now;
            }
        }
        Ok(devices)
    }

    /// Takes the device off the list, or, if it paired with a token, off its record, and closes every connection it has
    /// open at once.
    pub(crate) async fn device_revoke(&self, id: DeviceId) -> Result<(), ApiError> {
        let changing = self.remote.changing.lock().await;
        let key = id.as_str().to_string();
        let unlisted = self.on_the_list(move |list| dialing::client_list::remove(list, &key)).await?;
        let (forgetting, removing) = (id.as_str().to_string(), id.clone());
        let tokens = self
            .blocking(move |store| {
                store.remove_paired_device(&forgetting)?;
                store.remove_device(&removing)
            })
            .await;
        if unlisted || matches!(tokens, Ok(true)) {
            info!(name: "device.revoked", device = %id, "Revoked a device");
        }
        // Once the key is off the list, whether or not the store says so, so a connection it has can't outlast it. Nothing
        // between this and the answer but what has to be, since a client that revokes the key it's connected by is closed
        // with the rest, and hears the answer only if it's sent first.
        self.remote.close_all(&id);
        tokens?;
        self.stop_listening_if_unneeded(&changing).await
    }

    /// A device that's pairing over iroh, with the code from a pairing link: lists the key its connection proved, under
    /// the name it gave, and notes when. The code works once, and until it expires, as it does for a token. The device
    /// is the key the handshake proved, which is all the request holds to name it, and no hello says otherwise.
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

    /// The first request on a connection from the network, with a code from a pairing link. Revoking the device
    /// sets the connection's `revoke`.
    pub(crate) async fn pair(
        &self,
        code: &PairingCode,
        device_name: &str,
        revoke: &Revoke,
    ) -> Result<(DeviceToken, DeviceLink), ApiError> {
        let name = device_name_from(device_name)?;
        let _changing = self.claim(code).await?;
        let token = DeviceToken::from(random_text::<32>()?);
        let now = now_ms();
        let device = Device {
            id: new_id().into(),
            name: name.to_string(),
            paired_at_ms: now,
            last_seen_ms: now,
            connections: 0,
        };
        let (saving, hash) = (device.clone(), TokenHash::of(&token));
        self.blocking(move |store| store.add_device(&saving, &hash)).await?;
        info!(name: "device.paired", device = %device.id, "Paired a device");
        let link = self.remote.connected(&device, revoke);
        self.remote.codes.lock().paired(code, device);
        self.remote.paired.notify_waiters();
        Ok((token, link))
    }

    pub(crate) async fn authenticate(&self, token: &DeviceToken, revoke: &Revoke) -> Result<DeviceLink, ApiError> {
        let not_paired = || unauthorized("this device isn't paired with this hub, or was revoked. Pair it again");
        let hash = TokenHash::of(token);
        // Looked up before waiting on anything, so a connection with a wrong token holds up nobody.
        let device = self.blocking(move |store| store.device_with_token(&hash)).await?.ok_or_else(not_paired)?;
        // A revoke holds this while it removes the device and closes its connections. So the device is either gone
        // by now, and noting it was seen says so, or this connection is noted before the revoke looks for it.
        let _changing = self.remote.changing.lock().await;
        let (id, now) = (device.id.clone(), now_ms());
        if !self.blocking(move |store| store.device_seen(&id, now)).await? {
            return Err(not_paired());
        }
        Ok(self.remote.connected(&device, revoke))
    }

    pub(crate) async fn device_disconnected(&self, link: &DeviceLink) {
        self.remote.disconnected(link);
        let (id, now) = (link.device_id.clone(), now_ms());
        let seen = self
            .blocking(move |store| {
                store.paired_device_seen(id.as_str(), now)?;
                store.device_seen(&id, now).map(drop)
            })
            .await;
        if let Err(e) = seen {
            warn!(
                name: "device.last_seen_unkept",
                device = %link.device_id,
                error = %e,
                "Couldn't note when a device was last seen"
            );
        }
    }

    async fn codes_expired(&self) {
        let changing = self.remote.changing.lock().await;
        self.remote.codes.lock().forget_expired(Instant::now());
        if let Err(e) = self.stop_listening_if_unneeded(&changing).await {
            warn!(
                name: "device.listening_unchecked",
                error = %e,
                "Couldn't check whether to keep listening for devices"
            );
        }
    }

    async fn stop_listening_if_unneeded(&self, _changing: &MutexGuard<'_, ()>) -> Result<(), ApiError> {
        let open = self.remote.codes.lock().any_open(Instant::now());
        if !open && !self.blocking(Store::has_devices).await? {
            self.remote.stop_listening().await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
