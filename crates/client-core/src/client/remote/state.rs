use protocol::model::DeviceId;
use protocol::pairing::{DeviceToken, Fingerprint, PairingLink};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

use super::race::{self, Lost};
use crate::client::transport::Transport;
use crate::client::{ClientError, Connection, Introduction, Result};
use protocol::client::devices;

/// One budget for authenticating and the hello together, so a peer that connects and then says nothing can't leave
/// the app joining forever.
const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);

/// An app keeps it as JSON with a string for each field, and `Debug` leaves the token out.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RemoteHub {
    pub hub_name: String,
    /// Each `host:port`, in the order to try them.
    pub hosts: Vec<String>,
    pub fingerprint: Fingerprint,
    pub device_id: DeviceId,
    pub token: DeviceToken,
}

/// A code works once, so if this fails after reaching the hub, pairing again needs a new link.
pub fn pair(link: &PairingLink, device_name: &str) -> Result<RemoteHub> {
    pair_with(link, device_name, OPERATION_TIMEOUT)
}

#[cfg(any(test, feature = "testing"))]
pub fn pair_with_timeout(link: &PairingLink, device_name: &str, timeout: Duration) -> Result<RemoteHub> {
    pair_with(link, device_name, timeout)
}

fn pair_with(link: &PairingLink, device_name: &str, timeout: Duration) -> Result<RemoteHub> {
    let connection = open(&link.hosts, &link.fingerprint, timeout)?;
    let devices::Paired { device_id, token } = connection.call_until(
        devices::Pair { code: link.code.clone(), device_name: device_name.to_string() },
        Some(Instant::now() + timeout),
    )?;
    Ok(RemoteHub {
        hub_name: link.hub_name.clone(),
        hosts: link.hosts.clone(),
        fingerprint: link.fingerprint.clone(),
        device_id,
        token,
    })
}

impl Connection {
    /// Tries every host at once, favouring them in order. A hub refuses what only its own machine may ask, such as
    /// stopping it.
    pub fn connect_remote(hub: &RemoteHub, introduction: impl Into<Introduction>) -> Result<Connection> {
        Self::connect_remote_with(hub, introduction.into(), OPERATION_TIMEOUT)
    }

    fn connect_remote_with(hub: &RemoteHub, introduction: Introduction, timeout: Duration) -> Result<Connection> {
        let connection = open(&hub.hosts, &hub.fingerprint, timeout)?;
        let deadline = Some(Instant::now() + timeout);
        connection.call_until(devices::Authenticate { token: hub.token.clone() }, deadline)?;
        let _ = connection.inner.device.set(hub.device_id.clone());
        connection.hello_until(introduction, deadline)?;
        Ok(connection)
    }

    /// A connection that hasn't authenticated.
    #[cfg(any(test, feature = "testing"))]
    pub fn open_remote(hosts: &[String], fingerprint: &Fingerprint) -> Result<Connection> {
        open(hosts, fingerprint, OPERATION_TIMEOUT)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn connect_remote_with_timeout(hub: &RemoteHub, client_name: &str, timeout: Duration) -> Result<Connection> {
        Self::connect_remote_with(hub, client_name.into(), timeout)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn open_remote_with_timeout(
        hosts: &[String],
        fingerprint: &Fingerprint,
        timeout: Duration,
    ) -> Result<Connection> {
        open(hosts, fingerprint, timeout)
    }
}

fn open(hosts: &[String], fingerprint: &Fingerprint, timeout: Duration) -> Result<Connection> {
    Connection::over(reach(hosts, fingerprint, timeout)?)
}

/// It says the hub has another key only if every host answered with one, since that means pairing again. Otherwise the
/// hub couldn't be reached, as when its machine is asleep and another machine has an address it had.
fn reach(hosts: &[String], fingerprint: &Fingerprint, timeout: Duration) -> Result<Transport> {
    race::race(hosts, fingerprint, timeout).map_err(|lost| match lost {
        Lost { all_not_pinned: true, not_pinned, .. } => {
            ClientError::FingerprintMismatch { host: not_pinned.into_iter().next().unwrap_or_default() }
        }
        Lost { not_pinned, last, .. } => ClientError::Unreachable { hosts: hosts.to_vec(), last, not_pinned },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app keeps it as JSON, so its form can't change.
    #[test]
    fn a_kept_hub_is_plain_text_and_its_token_stays_out_of_debug_output() {
        let fingerprint = Fingerprint::of_sha256([0; 32]);
        let hub = RemoteHub {
            hub_name: "Mac".to_string(),
            hosts: vec!["mac.local:7867".to_string()],
            fingerprint: fingerprint.clone(),
            device_id: DeviceId::from("d"),
            token: DeviceToken::from("s3cret"),
        };

        let json = serde_json::to_value(&hub).unwrap();

        let expected = serde_json::json!({
            "hub_name": "Mac",
            "hosts": ["mac.local:7867"],
            "fingerprint": fingerprint.as_str(),
            "device_id": "d",
            "token": "s3cret",
        });
        assert_eq!(json, expected);
        let kept: RemoteHub = serde_json::from_value(json).unwrap();
        assert_eq!((kept.fingerprint, kept.token), (hub.fingerprint.clone(), hub.token.clone()));
        assert!(!format!("{hub:?}").contains("s3cret"));
    }

    #[test]
    fn a_hub_that_answers_nowhere_is_unreachable() {
        // The system never hands out port 1 for port 0, which is what tests listen on, so unlike a port another test
        // freed, nothing can take it while this looks.
        let closed = "127.0.0.1:1".to_string();

        let error = open(std::slice::from_ref(&closed), &Fingerprint::of_sha256([0; 32]), OPERATION_TIMEOUT)
            .map(drop)
            .unwrap_err();

        assert!(matches!(error, ClientError::Unreachable { hosts, .. } if hosts == [closed]));
    }
}
