//! A hub a device paired with, which it dials by its key through the relay its pairing link named.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use client_core::{ClientError, Connection, Introduction, Result};
use client_endpoint::{ClientKey, DialError, PairedEndpoint, Route, not_listed};
use connection_iroh::TransportError;
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::{HubAddress, PairRequest};
use protocol::model::{ClientDevice, DeviceId, HubKey};
use protocol::pairing::PairingLink;
use serde::{Deserialize, Serialize};

use crate::wire::{block_on, wire};

/// How long pairing, or a dial and its hello, gets, through a relay across networks.
const WITHIN: Duration = Duration::from_secs(20);

/// What a device keeps of a hub it paired with. No secret: the hub knows the device by its own key, and the device
/// knows the hub by the key here, which a connection has to prove.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedHub {
    pub hub_name: String,
    /// The hub's iroh key.
    pub hub_key: HubKey,
    /// Its home relay, if it had reached one when the link was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
    /// Where it was directly when the link was made, which a link names only for a hub with no relay.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct: Vec<SocketAddr>,
}

impl PairedHub {
    fn address(&self) -> HubAddress {
        HubAddress { key: self.hub_key.to_string(), relay: self.relay.clone(), direct: self.direct.clone() }
    }
}

/// Lines for a person: the start of the hub's key, and the host of its relay if it names one.
pub fn where_it_is(key: &str, relay: Option<&str>) -> Vec<String> {
    let key = format!("{}…", key.get(..16).unwrap_or(key));
    let relay = relay.and_then(|relay| relay.split("://").nth(1)).map(|rest| rest.trim_end_matches('/').to_string());
    std::iter::once(key).chain(relay).collect()
}

/// Pairs with the hub `link` is to, as the device `key` called `device_name`, by `route`, and returns what to dial it
/// again with. A code works once, so a failure after reaching the hub needs a new link.
pub fn pair(link: &PairingLink, key: &ClientKey, route: Route, device_name: &str) -> Result<PairedHub> {
    let hub = PairedHub {
        hub_name: link.hub_name.clone(),
        hub_key: HubKey::from(link.hub_key.clone()),
        relay: link.relay.clone(),
        direct: link.direct.clone(),
    };
    let request = PairRequest { code: link.code.clone(), device_name: device_name.to_string() };
    let (address, key) = (hub.address(), key.clone());
    let paired = block_on(async move {
        let endpoint = PairedEndpoint::of(&key, route, &address).await?;
        let paired = tokio::time::timeout(WITHIN, endpoint.pair(&address, &request))
            .await
            .map_err(|_| DialError::from(TransportError::Dial(format!("no answer within {WITHIN:?}"))))
            .and_then(|paired| paired);
        endpoint.let_go().await;
        paired
    })?;
    paired.map_err(refused_or_unreached)?;
    Ok(hub)
}

/// Connects to the hub as the device `key`, by `route`, and says hello as the client `client`, such as `desktop`. The
/// hello names the device by its key, as the hub's records do. The dial and the hello share [`WITHIN`], so a silent hub
/// can't hold the connection.
pub fn connect(hub: &PairedHub, key: &ClientKey, route: Route, client: &str) -> Result<Connection> {
    connect_within(hub, key, route, client, WITHIN)
}

fn connect_within(
    hub: &PairedHub,
    key: &ClientKey,
    route: Route,
    client: &str,
    within: Duration,
) -> Result<Connection> {
    let deadline = Instant::now() + within;
    let (address, dialing_as) = (hub.address(), key.clone());
    let (transport, dialed) = block_on(async move {
        let endpoint = PairedEndpoint::of(&dialing_as, route, &address).await?;
        let dialed = match tokio::time::timeout(within, endpoint.dial(&address)).await {
            Ok(Ok(dialed)) => {
                let connection = dialed.connection.clone();
                Ok((wire(dialed, endpoint.closer(), None), connection))
            }
            Ok(Err(e)) => Err(e),
            Err(_) => Err(TransportError::Dial(format!("no handshake within {within:?}")).into()),
        };
        endpoint.let_go().await;
        dialed
    })?
    .map_err(refused_or_unreached)?;
    let connection = Connection::over(transport)?;
    let device = ClientDevice { id: DeviceId::from(key.public()), name: client.to_string() };
    // A hub that doesn't list the key refuses it in the handshake, which the connection says by closing, so the first
    // thing said fails, with whatever it fails with as it's cut off.
    connection
        .hello_until(Introduction::on(client, device), Some(deadline))
        .map_err(|e| if refused_in_the_handshake(&dialed) { not_paired() } else { e })?;
    Ok(connection)
}

/// The close can reach the client just after the stream failed, so a closing connection is given a moment to say so.
fn refused_in_the_handshake(dialed: &connection_iroh::Connection) -> bool {
    const SAYS_WITHIN: Duration = Duration::from_secs(1);
    let closed = block_on(async { tokio::time::timeout(SAYS_WITHIN, dialed.closed()).await });
    closed.ok().and_then(std::result::Result::ok).is_some_and(|reason| not_listed(&reason))
}

fn not_paired() -> ClientError {
    ApiError::new(ErrorCode::Unauthorized, "this device isn't paired with this hub, or was revoked. Pair it again")
        .into()
}

fn refused_or_unreached(e: DialError) -> ClientError {
    match e {
        DialError::Refused(why) => ApiError::new(ErrorCode::Unauthorized, why).into(),
        DialError::NotListed => not_paired(),
        other => ClientError::Io(std::io::Error::new(std::io::ErrorKind::ConnectionRefused, other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use hub_endpoint::{Clients, HubEndpoint, LOOPBACK_PORTS, Relays, client_list};

    use super::*;

    async fn loopback(dir: &std::path::Path, listed: Option<&ClientKey>) -> (PairedHub, HubEndpoint) {
        let list = dir.join("authorized-clients");
        if let Some(key) = listed {
            client_list::add(&list, &key.public(), "test").unwrap();
        }
        let clients = Clients { list, pairing: false };
        let hub =
            HubEndpoint::bind(&dir.join("endpoint.json"), Relays::None, LOOPBACK_PORTS, Some(&clients)).await.unwrap();
        let address = hub.address().await;
        let paired =
            PairedHub { hub_name: "Studio".into(), hub_key: address.key.into(), relay: None, direct: address.direct };
        (paired, hub)
    }

    /// An older hub ignores the offer in hello. It only knows how to answer a numbered call on that same stream.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_client_keeps_calls_on_control_when_the_hub_doesnt_accept_streams() {
        use connection_iroh::{read_frame, write_frame};
        use serde_json::{Value, json};

        let dir = tempfile::tempdir().unwrap();
        let key = ClientKey::make();
        let (paired, hub) = loopback(dir.path(), Some(&key)).await;
        let exchange = async move {
            let peer = hub.accept().await.unwrap().await.unwrap();
            let (mut send, mut recv) = peer.accept_bi().await.unwrap();
            let hello: Value = read_frame(&mut recv).await.unwrap();
            assert_eq!(hello["request"]["streams"], true);
            let reply = json!({
                "frame": "reply", "id": hello["id"],
                "response": {"result": "hello", "protocol_version": 6, "hub_version": "older"}
            });
            write_frame(&mut send, &reply).await.unwrap();
            let call: Value = tokio::select! {
                read = read_frame(&mut recv) => read.unwrap(),
                _ = peer.accept_bi() => panic!("client opened a stream without agreement"),
            };
            assert_eq!(call["request"], json!({"method":"repo_list"}));
            assert!(call["id"].is_u64());
            let reply = json!({"frame":"reply", "id":call["id"], "response":{"result":"repos", "repos":[]}});
            write_frame(&mut send, &reply).await.unwrap();
            peer.closed().await;
        };
        let serving = tokio::spawn(tokio::time::timeout(WITHIN, exchange));
        let client = connect(&paired, &key, Route::Any, "test").unwrap();
        assert!(client.project_list().unwrap().is_empty());
        drop(client);
        serving.await.unwrap().expect("the client finished its numbered call");
    }

    async fn silent_hub(dir: &std::path::Path, listed: Option<&ClientKey>) -> (PairedHub, tokio::task::JoinHandle<()>) {
        let (paired, hub) = loopback(dir, listed).await;
        let holding = tokio::spawn(async move {
            // Held, so the connection and its stream stay open and nothing is said on them.
            let mut held = Vec::new();
            while let Some(incoming) = hub.accept().await {
                if let Ok(connection) = incoming.await {
                    let stream = connection.accept_bi().await;
                    held.push((connection, stream));
                }
            }
        });
        (paired, holding)
    }

    /// A hub that finishes the handshake and takes the stream but never answers the hello doesn't hold the connection
    /// on connecting: the dial's own time covers the hello too.
    #[test]
    fn a_hub_that_never_answers_the_hello_is_given_up_on_when_the_dial_runs_out() {
        let dir = tempfile::tempdir().unwrap();
        let key = ClientKey::make();
        let (hub, holding) = block_on(silent_hub(dir.path(), Some(&key))).unwrap();

        let started = Instant::now();
        let error = connect_within(&hub, &key, Route::Any, "test", Duration::from_secs(2)).map(drop).unwrap_err();

        assert!(started.elapsed() < Duration::from_secs(10), "waited {:?}", started.elapsed());
        assert!(matches!(&error, ClientError::Io(e) if e.kind() == std::io::ErrorKind::TimedOut), "{error:?}");
        assert!(!error.needs_a_person(), "a hub that's slow is tried again: {error:?}");
        holding.abort();
    }

    /// A hub that doesn't list the device's key, because it was revoked or never paired, is refused, which is something
    /// only a person can fix, and not a hub that can't be reached, which would be tried again for ever.
    #[test]
    fn a_hub_that_doesnt_list_the_key_refuses_the_device_as_unauthorized_not_as_unreachable() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, holding) = block_on(silent_hub(dir.path(), None)).unwrap();

        let error =
            connect_within(&hub, &ClientKey::make(), Route::Any, "test", Duration::from_secs(5)).map(drop).unwrap_err();

        assert!(error.is_unauthorized() && error.needs_a_person(), "{error:?}");
        holding.abort();
    }
}
