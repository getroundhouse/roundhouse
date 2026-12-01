//! A hub a device paired with, which it dials by its key through the relay its pairing link named.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use client_core::{ClientError, Connection, Introduction, Result};
use client_endpoint::{ClientEndpoint, ClientKey, DialError};
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::{HubAddress, PairRequest};
use protocol::model::DeviceId;
use protocol::pairing::PairingLink;
use serde::{Deserialize, Serialize};

use crate::wire::{block_on, wire};

/// How long pairing, or a dial and its handshake, gets, through a relay across networks.
const WITHIN: Duration = Duration::from_secs(20);

/// What a device keeps of a hub it paired with. No secret: the hub knows the device by its key, which is the device's own,
/// and the same for every hub, and the device knows the hub by the key here, which a connection has to prove.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedHub {
    pub hub_name: String,
    /// The hub's iroh key, as iroh writes it.
    pub hub_key: String,
    /// Its home relay, if it had reached one when the link was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
    /// Where it was directly when the link was made, which a link names only for a hub with no relay.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct: Vec<SocketAddr>,
    /// This device, as the hub lists it: the public half of its key.
    pub device_id: DeviceId,
}

impl PairedHub {
    fn address(&self) -> HubAddress {
        HubAddress { key: self.hub_key.clone(), relay: self.relay.clone(), direct: self.direct.clone() }
    }
}

/// Pairs with the hub `link` is to, with the code in it, as the device `key` is, called `device_name`, and returns what to
/// keep to dial it again. A code works once, so if this fails after reaching the hub, pairing again needs a new link.
pub fn pair(link: &PairingLink, key: &ClientKey, device_name: &str) -> Result<PairedHub> {
    let Some(hub_key) = link.hub_key.clone() else {
        return Err(ClientError::Unexpected(
            "this link is from a hub that can't pair by key. Update Roundhouse on that machine, then make a new link"
                .into(),
        ));
    };
    let hub = PairedHub {
        hub_name: link.hub_name.clone(),
        hub_key,
        relay: link.relay.clone(),
        direct: link.direct.clone(),
        device_id: DeviceId::from(key.public()),
    };
    let request = PairRequest { code: link.code.clone(), device_name: device_name.to_string() };
    let (address, key) = (hub.address(), key.clone());
    let paired = block_on(async move {
        let endpoint = ClientEndpoint::bind_for(&key, &address).await?;
        let paired = tokio::time::timeout(WITHIN, endpoint.pair(&request))
            .await
            .map_err(|_| DialError::Dial(format!("no answer within {WITHIN:?}")))
            .and_then(|paired| paired);
        endpoint.close().await;
        paired
    })?;
    paired.map_err(refused_or_unreached)?;
    Ok(hub)
}

/// Connects to the hub as the device `key` is, which the hub admits in the handshake if it lists the key, and says hello.
pub fn connect(hub: &PairedHub, key: &ClientKey, introduction: impl Into<Introduction>) -> Result<Connection> {
    let (address, key) = (hub.address(), key.clone());
    let wire = block_on(async move {
        let endpoint = Arc::new(ClientEndpoint::bind_for(&key, &address).await?);
        match tokio::time::timeout(WITHIN, endpoint.dial_hub()).await {
            Ok(Ok(dialed)) => {
                let connection = dialed.connection.clone();
                Ok((wire(dialed, endpoint, None), connection))
            }
            Ok(Err(e)) => {
                endpoint.close().await;
                Err(e)
            }
            Err(_) => {
                endpoint.close().await;
                Err(DialError::Dial(format!("no handshake within {WITHIN:?}")))
            }
        }
    })?
    .map_err(refused_or_unreached)?;
    let (wire, dialed) = wire;
    let connection = Connection::over(wire.transport)?;
    // A hub that doesn't list the key refuses it in the handshake, which the connection says by closing, so the first
    // thing said fails, with whatever it fails with as it's cut off.
    connection.hello(introduction.into()).map_err(|e| match dialed.close_reason() {
        Some(client_endpoint::ConnectionError::ApplicationClosed(closed))
            if closed.error_code == client_endpoint::NOT_LISTED.into() =>
        {
            not_paired()
        }
        _ => e,
    })?;
    Ok(connection)
}

fn not_paired() -> ClientError {
    ApiError::new(ErrorCode::Unauthorized, "this device isn't paired with this hub, or was revoked. Pair it again")
        .into()
}

fn refused_or_unreached(e: DialError) -> ClientError {
    match e {
        DialError::Refused(why) => ApiError::new(ErrorCode::Unauthorized, why).into(),
        other => ClientError::Io(std::io::Error::new(std::io::ErrorKind::ConnectionRefused, other.to_string())),
    }
}
