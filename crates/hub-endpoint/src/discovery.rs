//! Private discovery keys live outside the client list and the database. As described in
//! docs/decisions/nearby-discovery.md, the hub serializes these operations with pairing and
//! revocation. Run them on a blocking thread. If the client list can't be read, publish nothing.

use std::io;
use std::path::Path;

use connection_iroh::EndpointId;
use connection_iroh::nearby::{DiscoveryKey, PairedKeys};

use crate::{EndpointError, client_list, private_file};

/// The directory belongs to one hub identity. Derive the key on a successfully authorized connection.
pub fn save(dir: &Path, device: EndpointId, key: &DiscoveryKey) -> Result<(), EndpointError> {
    let path = dir.join(device.to_string());
    private_files::create_dir_all(dir)
        .and_then(|()| private_file::write(&path, key.as_bytes()))
        .map_err(|source| EndpointError::KeyFile { path, source })
}

pub fn forget(dir: &Path, device: EndpointId) -> Result<(), EndpointError> {
    let path = dir.join(device.to_string());
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(EndpointError::KeyFile { path, source }),
    }
}

/// Start from the authorized keys so an interrupted deletion cannot re-advertise a revoked device.
/// A local client or an older pairing may have no discovery key.
pub fn authorized(dir: &Path, list: &Path) -> Result<PairedKeys, EndpointError> {
    let mut keys = PairedKeys::new();
    for entry in client_list::read(list)? {
        let Ok(device) = entry.key.parse::<EndpointId>() else { continue };
        match load(dir, device) {
            Ok(Some(key)) => {
                keys.insert(device, key);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(name: "discovery.key_unreadable", %error, "Skipping an unreadable discovery key");
            }
        }
    }
    Ok(keys)
}

pub fn load(dir: &Path, device: EndpointId) -> Result<Option<DiscoveryKey>, EndpointError> {
    let path = dir.join(device.to_string());
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(EndpointError::KeyFile { path, source }),
    };
    // A damaged record should only affect its own pairing. Client 7 can restore it after admission.
    let Ok(key) = bytes.try_into() else {
        tracing::warn!(name: "discovery.invalid_key", "Ignoring a malformed discovery key");
        return Ok(None);
    };
    Ok(Some(DiscoveryKey::from_bytes(key)))
}

#[cfg(test)]
mod tests {
    use client_endpoint::{ClientKey, PairedEndpoint, Route};
    use connection_iroh::{read_frame, write_frame};
    use protocol::client::Outcome;
    use protocol::dialing::{ClientProtocol, DevicePaired, PAIR_ALPN, PairRequest};
    use protocol::pairing::PairingCode;

    use super::*;
    use crate::{Clients, HubEndpoint, LOOPBACK_PORTS, Relays};

    #[test]
    fn an_unreadable_discovery_key_only_hides_its_own_device() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("authorized-clients");
        let secrets = dir.path().join("discovery");
        let phone = ClientKey::make().public();
        let tablet = ClientKey::make().public();
        client_list::add(&list, &phone, "phone").unwrap();
        client_list::add(&list, &tablet, "tablet").unwrap();
        save(&secrets, phone.parse().unwrap(), &DiscoveryKey::from_bytes([1; 32])).unwrap();
        std::fs::create_dir(secrets.join(&tablet)).unwrap();

        let keys = authorized(&secrets, &list).unwrap();
        assert_eq!(keys.len(), 1);
        assert!(keys.contains_key(&phone.parse::<EndpointId>().unwrap()));
        assert!(authorized(&secrets, dir.path()).is_err());
    }

    #[tokio::test]
    async fn pairing_derives_the_same_key_and_revocation_survives_interrupted_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("authorized-clients");
        let secrets = dir.path().join("discovery");
        let clients = Clients { protocols: ClientProtocol::SUPPORTED, list: list.clone(), pairing: true };
        let hub = HubEndpoint::bind(&dir.path().join("endpoint"), Relays::None, LOOPBACK_PORTS, Some(&clients))
            .await
            .unwrap();
        let address = hub.address().await.unwrap();
        let client = ClientKey::make();
        let id = client.public().parse::<EndpointId>().unwrap();
        let phone = PairedEndpoint::of(&client, Route::Any, &address).await.unwrap();
        let request = PairRequest { discovery: true, code: PairingCode::from("one-use"), device_name: "phone".into() };

        let (reply, hub_key) = tokio::join!(phone.pair_with_discovery(&address, &request), async {
            let connection = hub.accept().await.unwrap().await.unwrap();
            assert_eq!(connection.alpn(), PAIR_ALPN);
            assert_eq!(connection.remote_id(), id);
            let (mut send, mut recv) = connection.accept_bi().await.unwrap();
            assert_eq!(read_frame::<PairRequest>(&mut recv).await.unwrap(), request);
            let key = DiscoveryKey::derive(&connection).unwrap();
            let response = Outcome::Response(DevicePaired { discovery: true, device_id: client.public().into() });
            write_frame(&mut send, &response).await.unwrap();
            connection.closed().await;
            key
        });
        let (_, phone_key) = reply.unwrap();
        let phone_key = phone_key.unwrap();
        let public = client.public();
        tokio::task::spawn_blocking(move || {
            client_list::add(&list, &public, "phone").unwrap();
            assert!(authorized(&secrets, &list).unwrap().is_empty());
            save(&secrets, id, &hub_key).unwrap();
            let keys = authorized(&secrets, &list).unwrap();
            assert_eq!(keys.len(), 1);
            assert!(keys[&id].as_bytes().eq(phone_key.as_bytes()), "the two ends derived different keys");
            assert_eq!(std::fs::read_to_string(&list).unwrap(), format!("{public} phone\n"));

            client_list::remove(&list, &public).unwrap();
            assert!(authorized(&secrets, &list).unwrap().is_empty());
            forget(&secrets, id).unwrap();
            forget(&secrets, id).unwrap();
            assert!(!secrets.join(id.to_string()).exists());
        })
        .await
        .unwrap();
    }
}
