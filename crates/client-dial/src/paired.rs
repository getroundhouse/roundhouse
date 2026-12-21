//! A paired hub keeps its identity across changes to its addresses and relay.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use client_core::runtime::spawn_owned;
use client_core::{ClientError, Connection, Introduction, Result};
use client_endpoint::{ClientKey, DialError, DiscoveryKey, Negotiated, Offer, PairedEndpoint, Route, not_listed};
use connection_iroh::TransportError;
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::{HubAddress, PairRequest};
use protocol::model::HubKey;
use protocol::pairing::PairingLink;
use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;

use crate::discovery::Discovery;
use crate::{Channel, block_on};

/// How long pairing, or a dial and its hello, gets, through a relay across networks.
pub(super) const WITHIN: Duration = Duration::from_secs(20);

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
pub fn pair(
    runtime: &Handle,
    link: &PairingLink,
    key: &ClientKey,
    route: Route,
    device_name: &str,
) -> Result<PairedHub> {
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
    let paired = block_on(runtime, async move {
        with_paired_endpoint(&dialing_as, route, &address, WITHIN, "no answer", async |endpoint| {
            endpoint.pair_with_discovery(&address, &request).await
        })
        .await
    })?;
    let (_, secret) = paired.map_err(refused_or_unreached)?;
    discovery.paired(secret.as_ref())?;
    Ok(hub)
}

/// Connects to the hub as the device `key`, by `route`, and says hello as the client `client`, such as `desktop`. The
/// hello names the device by its key, as the hub's records do. The dial and the hello share [`WITHIN`], so a silent hub
/// can't hold the connection.
pub fn connect(runtime: &Handle, hub: &PairedHub, key: &ClientKey, route: Route, client: &str) -> Result<Connection> {
    connect_within(runtime, hub, key, route, client, WITHIN)
}

fn connect_within(
    runtime: &Handle,
    hub: &PairedHub,
    key: &ClientKey,
    route: Route,
    client: &str,
    within: Duration,
) -> Result<Connection> {
    let discovery = Discovery::for_hub(key, &hub.hub_key)?;
    let saved = discovery.read()?;
    let deadline = Instant::now() + within;
    let dialed = reach(runtime, hub, key, route, within, saved.clone())?;
    let wire = dialed.connection().clone();
    let channel = Channel::new(dialed, runtime.clone(), None);
    discovery.check_current()?;
    let connection = channel.connect(Introduction::on(client, client), deadline)?;
    discovery.check_current()?;
    if discovery.enabled()
        && let Some(client) = connection.application_client()
    {
        let check = discovery.nearby(client.clone(), wire, saved);
        let failed = connection.application_failed();
        // Discovery can finish after connect returns and reports errors on the connection.
        spawn_owned(runtime, async move {
            // A lost reply leaves repair for the next connection. A store error needs a person.
            if let Err(error @ ClientError::NoKey(_)) = check.await {
                failed(error);
            }
        })
        .detach();
    }
    Ok(connection)
}

pub(super) fn reach(
    runtime: &Handle,
    hub: &PairedHub,
    key: &ClientKey,
    route: Route,
    within: Duration,
    nearby: Option<DiscoveryKey>,
) -> Result<Negotiated> {
    let (address, dialing_as) = (hub.address(), key.clone());
    block_on(runtime, async move {
        with_paired_endpoint(&dialing_as, route, &address, within, "no handshake", async |endpoint| {
            endpoint.negotiate_with_discovery(&address, Offer::Application, nearby).await
        })
        .await
    })?
    .map_err(refused_or_unreached)
}

/// Bounds acquisition, the paired operation, and waiting for last-owner cleanup to one deadline `within`. Cleanup still
/// starts synchronously and finishes in the background if `within` expires, without discarding a completed result.
async fn with_paired_endpoint<T>(
    key: &ClientKey,
    route: Route,
    address: &HubAddress,
    within: Duration,
    timeout_message: &str,
    op: impl AsyncFnOnce(&PairedEndpoint) -> std::result::Result<T, DialError>,
) -> std::result::Result<T, DialError> {
    let deadline = tokio::time::Instant::now() + within;
    let mut acquired = None;
    let result = match tokio::time::timeout_at(deadline, async {
        let endpoint = acquired.insert(PairedEndpoint::of(key, route, address).await?);
        op(endpoint).await
    })
    .await
    {
        Ok(result) => result,
        Err(_) => Err(TransportError::Dial(format!("{timeout_message} within {within:?}")).into()),
    };
    if let Some(endpoint) = acquired {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        endpoint.let_go_within(remaining).await;
    }
    result
}

/// The close can reach the client just after the stream failed, so a closing connection is given a moment to say so.
pub(crate) fn refused_by_key(runtime: &Handle, dialed: &connection_iroh::Connection) -> bool {
    const SAYS_WITHIN: Duration = Duration::from_secs(1);
    let closed = block_on(runtime, async { tokio::time::timeout(SAYS_WITHIN, dialed.closed()).await });
    closed.ok().and_then(std::result::Result::ok).is_some_and(|reason| not_listed(&reason))
}

pub(crate) fn not_paired() -> ClientError {
    ApiError::new(ErrorCode::Unauthorized, "this device isn't paired with this hub, or was revoked. Pair it again")
        .into()
}

pub fn refused_or_unreached(e: DialError) -> ClientError {
    match e {
        DialError::Refused(why) => ApiError::new(ErrorCode::Unauthorized, why).into(),
        DialError::NotListed => not_paired(),
        DialError::NoSharedProtocol => ApiError::new(ErrorCode::VersionMismatch, e.to_string()).into(),
        DialError::Transport(_) | DialError::NotAClientKey => {
            ClientError::Io(std::io::Error::new(std::io::ErrorKind::ConnectionRefused, e))
        }
    }
}

#[cfg(test)]
mod tests {
    use hub_endpoint::{Clients, HubEndpoint, LOOPBACK_PORTS, Relays, client_list};
    use protocol::dialing::ClientProtocol;

    use super::*;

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
        let address = hub.address().await.unwrap();
        let paired =
            PairedHub { hub_name: "Studio".into(), hub_key: address.key.into(), relay: None, direct: address.direct };
        (paired, hub)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_paired_application_dial_reports_an_older_hub_without_opening_a_control_connection() {
        let check = |protocols: &'static [ClientProtocol]| async move {
            let dir = tempfile::tempdir().unwrap();
            let key = ClientKey::make();
            let (paired, hub) = offering(dir.path(), Some(&key), protocols).await;
            let runtime = Handle::current();
            let dialing = tokio::task::spawn_blocking(move || connect(&runtime, &paired, &key, Route::Any, "test"));
            let reject = async {
                assert!(hub.accept().await.unwrap().await.is_err(), "the application dialed an old ALPN");
            };
            let (result, ()) = waiting::task::for_signal("paired application dial and reject", async {
                tokio::join!(dialing, reject)
            })
            .await;
            let error = result.unwrap().err().expect("the dial should fail");
            assert!(error.is_version_mismatch(), "{error:?}");
            assert!(!client_core::hub_is_missing(&error), "{error:?}");
            hub.close().await;
        };
        tokio::join!(check(&[ClientProtocol::V6]), check(&[ClientProtocol::Legacy]));
    }

    async fn silent_hub(dir: &std::path::Path, listed: Option<&ClientKey>) -> (PairedHub, tokio::task::JoinHandle<()>) {
        let (paired, hub) = offering(dir, listed, &[ClientProtocol::V7]).await;
        let holding = tokio::spawn(async move {
            // Held, so the connection and its stream stay open and nothing is said on them.
            let mut held = Vec::new();
            while let Some(incoming) = hub.accept().await {
                if let Ok(connection) = incoming.await {
                    held.push(connection);
                }
            }
        });
        (paired, holding)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_dial_deadline_closes_an_unanswered_opening_read_on_the_last_connection() {
        let dir = tempfile::tempdir().unwrap();
        let key = ClientKey::make();
        let (address, hub) = offering(dir.path(), Some(&key), ClientProtocol::SUPPORTED).await;
        let runtime = Handle::current();
        let dialing = tokio::task::spawn_blocking(move || {
            connect_within(&runtime, &address, &key, Route::Any, "desktop", Duration::from_secs(2))
        });
        let peer = waiting::task::for_signal("hub to accept connection", hub.accept()).await.unwrap().await.unwrap();
        assert_eq!(peer.alpn(), ClientProtocol::V7.alpn());
        let _stream = waiting::task::for_signal("opening stream", peer.accept_bi()).await.unwrap();
        let error = waiting::task::for_signal("dial to time out", dialing).await.unwrap().err().unwrap();
        assert!(matches!(error, ClientError::Io(e) if e.kind() == std::io::ErrorKind::TimedOut));
        waiting::task::for_signal("wire to close after timeout", peer.closed()).await;
    }

    /// A hub that completes the handshake without serving a stream is retried under the dial's deadline.
    #[test]
    fn a_hub_that_never_serves_its_first_stream_is_given_up_on_when_the_dial_runs_out() {
        let runtime = crate::ClientRuntime::new("test-client").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let key = ClientKey::make();
        let (hub, holding) = block_on(runtime.handle(), silent_hub(dir.path(), Some(&key))).unwrap();

        let (done, finished) = std::sync::mpsc::channel();
        let handle = runtime.handle().clone();
        std::thread::spawn(move || {
            let result = connect_within(&handle, &hub, &key, Route::Any, "test", Duration::from_secs(2)).map(drop);
            let _ = done.send(result);
        });
        let error = finished
            .recv_timeout(waiting::LIMIT)
            .expect("connect_within to time out at its dial deadline")
            .unwrap_err();

        assert!(matches!(&error, ClientError::Io(e) if e.kind() == std::io::ErrorKind::TimedOut), "{error:?}");
        assert!(!error.needs_a_person(), "a hub that's slow is tried again: {error:?}");
        holding.abort();
    }

    /// A hub that doesn't list the device's key, because it was revoked or never paired, is refused, which is something
    /// only a person can fix, and not a hub that can't be reached, which would be tried again for ever.
    #[test]
    fn a_hub_that_doesnt_list_the_key_refuses_the_device_as_unauthorized_not_as_unreachable() {
        let runtime = crate::ClientRuntime::new("test-client").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (hub, holding) = block_on(runtime.handle(), silent_hub(dir.path(), None)).unwrap();

        let error =
            connect_within(runtime.handle(), &hub, &ClientKey::make(), Route::Any, "test", Duration::from_secs(5))
                .map(drop)
                .unwrap_err();

        assert!(error.is_unauthorized() && error.needs_a_person(), "{error:?}");
        holding.abort();
    }
}
