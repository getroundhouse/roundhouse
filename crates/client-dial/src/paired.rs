//! A paired hub keeps its identity across changes to its addresses and relay.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use client_core::{ClientError, Connection, Introduction, Result};
use client_endpoint::{ClientKey, DialError, DiscoveryKey, Negotiated, Offer, PairedEndpoint, Route, not_listed};
use connection_iroh::TransportError;
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::{HubAddress, PairRequest};
use protocol::model::HubKey;
use protocol::pairing::PairingLink;
use serde::{Deserialize, Serialize};

use crate::discovery::Discovery;
use crate::{Channel, block_on};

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
    pub(super) fn address(&self) -> HubAddress {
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
    let discovery = Discovery::for_hub(key, &hub.hub_key)?;
    let request =
        PairRequest { discovery: discovery.enabled(), code: link.code.clone(), device_name: device_name.to_string() };
    let (address, dialing_as) = (hub.address(), key.clone());
    let paired = block_on(async move {
        let endpoint = PairedEndpoint::of(&dialing_as, route, &address).await?;
        let paired = tokio::time::timeout(WITHIN, endpoint.pair_with_discovery(&address, &request))
            .await
            .map_err(|_| DialError::from(TransportError::Dial(format!("no answer within {WITHIN:?}"))))
            .and_then(|paired| paired);
        endpoint.let_go().await;
        paired
    })?;
    let (_, secret) = paired.map_err(refused_or_unreached)?;
    discovery.paired(secret.as_ref())?;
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
    let discovery = Discovery::for_hub(key, &hub.hub_key)?;
    let saved = discovery.read()?;
    let deadline = Instant::now() + within;
    let dialed = reach(hub, key, route, Offer::Application, within, saved.clone())?;
    let wire = dialed.connection().clone();
    let channel = Channel::new(dialed, None);
    discovery.check_current()?;
    let connection = channel.connect(Introduction::on(client, client), deadline)?;
    discovery.check_current()?;
    if discovery.enabled()
        && let Some(client) = connection.application_client()
    {
        let check = discovery.nearby(client.clone(), wire, saved);
        let failed = connection.application_failed();
        crate::wire::runtime()?.spawn(async move {
            // A lost reply leaves repair for the next connection. A store error needs a person.
            if let Err(error @ ClientError::NoKey(_)) = check.await {
                failed(error);
            }
        });
    }
    Ok(connection)
}

/// Inspect or manage a paired hub even when the application protocols no longer overlap.
pub fn admin(hub: &PairedHub, key: &ClientKey, route: Route) -> Result<client_core::HubAdmin> {
    let saved = Discovery::for_hub(key, &hub.hub_key)?.read()?;
    Channel::new(reach(hub, key, route, Offer::Admin, WITHIN, saved)?, None).admin()
}

fn reach(
    hub: &PairedHub,
    key: &ClientKey,
    route: Route,
    offer: Offer,
    within: Duration,
    nearby: Option<DiscoveryKey>,
) -> Result<Negotiated> {
    let (address, dialing_as) = (hub.address(), key.clone());
    block_on(async move {
        let endpoint = PairedEndpoint::of(&dialing_as, route, &address).await?;
        let dialed =
            match tokio::time::timeout(within, endpoint.negotiate_with_discovery(&address, offer, nearby)).await {
                Ok(result) => result,
                Err(_) => Err(TransportError::Dial(format!("no handshake within {within:?}")).into()),
            };
        endpoint.let_go().await;
        dialed
    })?
    .map_err(refused_or_unreached)
}

/// The close can reach the client just after the stream failed, so a closing connection is given a moment to say so.
pub(crate) fn refused_by_key(dialed: &connection_iroh::Connection) -> bool {
    const SAYS_WITHIN: Duration = Duration::from_secs(1);
    let closed = block_on(async { tokio::time::timeout(SAYS_WITHIN, dialed.closed()).await });
    closed.ok().and_then(std::result::Result::ok).is_some_and(|reason| not_listed(&reason))
}

pub(crate) fn not_paired() -> ClientError {
    ApiError::new(ErrorCode::Unauthorized, "this device isn't paired with this hub, or was revoked. Pair it again")
        .into()
}

pub(super) fn refused_or_unreached(e: DialError) -> ClientError {
    match e {
        DialError::Refused(why) => ApiError::new(ErrorCode::Unauthorized, why).into(),
        DialError::NotListed => not_paired(),
        other => ClientError::Io(std::io::Error::new(std::io::ErrorKind::ConnectionRefused, other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use client_endpoint::DiscoveryUnavailable;
    use hub_endpoint::{Clients, HubEndpoint, LOOPBACK_PORTS, Relays, client_list};
    use protocol::dialing::ClientProtocol;

    use super::*;

    async fn loopback(dir: &std::path::Path, listed: Option<&ClientKey>) -> (PairedHub, HubEndpoint) {
        offering(dir, listed, &[ClientProtocol::Legacy]).await
    }

    async fn offering(
        dir: &std::path::Path,
        listed: Option<&ClientKey>,
        protocols: &'static [ClientProtocol],
    ) -> (PairedHub, HubEndpoint) {
        let list = dir.join("authorized-clients");
        if let Some(key) = listed {
            client_list::add(&list, &key.public(), "test").unwrap();
        }
        let clients = Clients { protocols, list, pairing: false };
        let hub =
            HubEndpoint::bind(&dir.join("endpoint.json"), Relays::None, LOOPBACK_PORTS, Some(&clients)).await.unwrap();
        let address = hub.address().await;
        let paired =
            PairedHub { hub_name: "Studio".into(), hub_key: address.key.into(), relay: None, direct: address.direct };
        (paired, hub)
    }

    /// A future hub still speaks admin v1. Keep this peer independent of the rrpc codec so a change
    /// to the envelope or the first request can't silently strand clients on the other side of a break.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn only_admin_is_shared_so_the_first_stream_inspects_the_hub_to_identify_the_older_side() {
        let dir = tempfile::tempdir().unwrap();
        let key = ClientKey::make();
        let (paired, hub) = offering(dir.path(), Some(&key), ClientProtocol::ADMIN).await;
        let serving = tokio::spawn(async move {
            let peer = hub.accept().await.unwrap().await.unwrap();
            assert_eq!(peer.alpn(), b"roundhouse/admin/1");
            let (mut send, mut recv) = peer.accept_bi().await.unwrap();
            let mut header = [0; 8];
            recv.read_exact(&mut header).await.unwrap();
            assert_eq!(&header[..4], b"rrp\x01");
            let len = u32::from_be_bytes(header[4..].try_into().unwrap()) as usize;
            assert!(len < 100);
            let mut request = vec![0; len];
            recv.read_exact(&mut request).await.unwrap();
            // Only the time remaining in the last field varies.
            assert!(
                request.starts_with(b"\xa5\x01\x67AdminV1\x02\x6dAdmin.inspect\x03\x41\x80\x06\xf4\x07\x82"),
                "{request:?}"
            );
            // A plain Reply<HubStatus> with version "v" and only protocol 20.
            let reply = [
                0x82, 2, 0xa1, 1, 0x58, 40, 0xa1, 1, 0xb1, 1, 1, 2, 0x61, b'v', 3, 20, 4, 4, 5, 5, 6, 6, 7, 7, 8, 0xf5,
                9, 0x82, 2, 0xa0, 10, 10, 11, 11, 12, 12, 13, 0xf4, 14, 0xf5, 15, 20, 16, 16, 17, 17,
            ];
            send.write_all(&46_u32.to_be_bytes()).await.unwrap();
            send.write_all(&reply).await.unwrap();
            send.finish().unwrap();
            peer.closed().await;
        });
        let error = connect(&paired, &key, Route::Any, "client").err().unwrap();
        tokio::time::timeout(WITHIN, serving).await.unwrap().unwrap();
        assert_eq!(error.older_side(), Some(client_core::OlderSide::Client { hub_version: "v".into() }));
        assert!(error.needs_a_person());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn admin_inspects_an_unversioned_hub_without_a_hello() {
        use connection_iroh::{read_frame, write_frame};
        use serde_json::{Value, json};

        let dir = tempfile::tempdir().unwrap();
        let key = ClientKey::make();
        let (paired, hub) = loopback(dir.path(), Some(&key)).await;
        let serving = tokio::spawn(async move {
            let peer = hub.accept().await.unwrap().await.unwrap();
            assert_eq!(peer.alpn(), b"roundhouse/client");
            let (mut send, mut recv) = peer.accept_bi().await.unwrap();
            let first: Value = read_frame(&mut recv).await.unwrap();
            assert_eq!(first["request"], json!({"method": "hub_status"}));
            let reply = json!({
                "frame": "reply", "id": first["id"],
                "response": {"result": "hub_status", "pid": 7, "hub_version": "older", "protocol_version": 3,
                    "started_at_ms": 1, "workers": 0, "running_sessions": 0, "clients": 1}
            });
            write_frame(&mut send, &reply).await.unwrap();
            peer.closed().await;
        });
        let status = admin(&paired, &key, Route::Any).unwrap().status().unwrap();
        assert_eq!(status.hub_version, "older");
        assert!(!status.keeps_workers);
        tokio::time::timeout(WITHIN, serving).await.unwrap().unwrap();
    }

    /// An older hub ignores the offer in hello. It only knows how to answer a numbered call on that same stream.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_client_keeps_calls_on_control_when_the_hub_doesnt_accept_streams() {
        use connection_iroh::{read_frame, write_frame};
        use serde_json::{Value, json};

        struct Empty;
        impl client_endpoint::DiscoveryKeys for Empty {
            fn read(&self, _: &HubKey) -> std::result::Result<Option<DiscoveryKey>, DiscoveryUnavailable> {
                Ok(None)
            }

            fn set(&self, _: &HubKey, _: Option<&DiscoveryKey>) -> std::result::Result<(), DiscoveryUnavailable> {
                panic!("Client 6 cannot enroll the client");
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let key = ClientKey::make().with_discovery_keys(std::sync::Arc::new(Empty));
        let (paired, hub) = loopback(dir.path(), Some(&key)).await;
        let exchange = async move {
            let peer = hub.accept().await.unwrap().await.unwrap();
            let (mut send, mut recv) = peer.accept_bi().await.unwrap();
            let hello: Value = read_frame(&mut recv).await.unwrap();
            assert_eq!(hello["request"]["streams"], true);
            assert!(hello["request"].get("nearby").is_none());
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

    #[tokio::test]
    async fn the_dial_deadline_closes_an_unanswered_opening_read_on_the_last_connection() {
        let dir = tempfile::tempdir().unwrap();
        let key = ClientKey::make();
        let (address, hub) = offering(dir.path(), Some(&key), ClientProtocol::SUPPORTED).await;
        let dialing = tokio::task::spawn_blocking(move || {
            connect_within(&address, &key, Route::Any, "desktop", Duration::from_secs(2))
        });
        let peer = tokio::time::timeout(WITHIN, hub.accept()).await.unwrap().unwrap().await.unwrap();
        assert_eq!(peer.alpn(), ClientProtocol::V7.alpn());
        let _stream = tokio::time::timeout(WITHIN, peer.accept_bi()).await.unwrap().unwrap();
        let error = tokio::time::timeout(WITHIN, dialing).await.unwrap().unwrap().err().unwrap();
        assert!(matches!(error, ClientError::Io(e) if e.kind() == std::io::ErrorKind::TimedOut));
        tokio::time::timeout(Duration::from_secs(5), peer.closed()).await.expect("wire left open after timeout");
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
