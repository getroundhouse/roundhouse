use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use connection_iroh::{
    BindSockets, Dialed as IrohDialed, Dialer, EndpointId, EndpointSpec, RelayMap, RelayMode, direct_address,
    loopback_only, relay_url,
};
use parking_lot::Mutex;
use protocol::client::Outcome;
use protocol::dialing::{CLIENT_ALPN, DevicePaired, HubAddress, PAIR_ALPN, PairRequest};

use crate::client_endpoint::{Closer, Dialed, Negotiated, Offer, Selected, hub_dial_target, open};
use crate::error::{dial_error, iroh_dial_error};
use crate::searches::Searches;
use crate::{ClientKey, DialError, DiscoveryKey};

static SHARED: Mutex<BTreeMap<EndpointId, (Weak<Dialer>, Searches)>> = Mutex::new(BTreeMap::new());

/// What a client pairs with and dials hubs on other machines from, through the relays they name. Every one with the
/// same key shares one live endpoint and one discovery registry, since a relay passes a key's packets only to the
/// endpoint that last took the key's place there.
pub struct PairedEndpoint(Arc<Dialer>, Searches);

/// Which paths a [`PairedEndpoint`] takes to its hubs, fixed as it's bound, so every connection that shares it takes
/// the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Through the hub's relay, and directly once iroh finds a way.
    Any,
    /// Only through relays, as a phone behind a strict NAT does. A test's client and hub share a machine, so one that
    /// takes any path goes direct at once and never uses the relay.
    #[cfg(any(test, feature = "testing"))]
    RelaysOnly,
}

impl PairedEndpoint {
    /// The live endpoint with `key`, bound now if nothing usable holds one, by `route` and with the relay `hub` names
    /// as its home. Those two count only as it binds, so the first to bind it decides them for every connection that
    /// shares it. It reaches any other hub's relay as it dials that hub.
    pub async fn of(key: &ClientKey, route: Route, hub: &HubAddress) -> Result<Self, DialError> {
        let home = hub.relay.as_deref().map(relay_url).transpose()?;
        let relays = home.map_or_else(RelayMap::empty, RelayMap::from);
        let sockets = match route {
            Route::Any if loopback_only(hub) => BindSockets::Loopback(0),
            Route::Any => BindSockets::Network { port: 0, external: None },
            #[cfg(any(test, feature = "testing"))]
            Route::RelaysOnly => BindSockets::RelayOnly,
        };
        let attach_lookup = match route {
            Route::Any => !loopback_only(hub),
            #[cfg(any(test, feature = "testing"))]
            Route::RelaysOnly => false,
        };
        let spec = EndpointSpec {
            key: key.secret(),
            sockets,
            relay: RelayMode::Custom(relays),
            alpns: Vec::new(),
            silent_within: None,
            portmapper: false,
        };
        let (dialer, searches) = shared_key(spec, attach_lookup);
        dialer.ensure_live().await.map_err(iroh_dial_error)?;
        Ok(Self(dialer, searches))
    }

    /// Dials `hub` and opens the stream the client protocol runs on. A hub that doesn't list this client's key refuses
    /// it, which is [`DialError::NotListed`].
    pub async fn dial(&self, hub: &HubAddress) -> Result<Dialed, DialError> {
        open(self.dial_paired(hub, &[CLIENT_ALPN], false).await?.connection).await
    }

    pub async fn negotiate(&self, hub: &HubAddress, offer: Offer) -> Result<Negotiated, DialError> {
        self.negotiate_with_discovery(hub, offer, None).await
    }

    pub async fn negotiate_with_discovery(
        &self,
        hub: &HubAddress,
        offer: Offer,
        key: Option<DiscoveryKey>,
    ) -> Result<Negotiated, DialError> {
        let search = if let Some(key) = key.filter(|_| !loopback_only(hub)) {
            Some(self.1.begin(direct_address(hub)?.id, key))
        } else {
            None
        };
        let dialed = self.dial_paired(hub, &offer.alpns(), search.is_some()).await?;
        let (_, companion_options) = hub_dial_target(hub, false)?;
        Ok(Negotiated(Selected::on(dialed, companion_options).await?, self.closer()))
    }

    /// Exercise a single protocol without changing the application's offers or opening a stream.
    #[cfg(feature = "testing")]
    pub async fn dial_protocol(
        &self,
        hub: &HubAddress,
        protocol: protocol::dialing::ClientProtocol,
    ) -> Result<connection_iroh::Connection, DialError> {
        Ok(self.dial_paired(hub, &[protocol.alpn()], false).await?.connection)
    }

    /// Pairs with `hub`, with the code from its pairing link, under `device_name`, and returns what the hub listed this
    /// client as. The hub then admits this key on [`PairedEndpoint::dial`].
    pub async fn pair(&self, hub: &HubAddress, request: &PairRequest) -> Result<DevicePaired, DialError> {
        self.pair_with_discovery(hub, request).await.map(|(paired, _)| paired)
    }

    /// As in docs/decisions/nearby-discovery.md, keep the key separately from the saved hub.
    pub async fn pair_with_discovery(
        &self,
        hub: &HubAddress,
        request: &PairRequest,
    ) -> Result<(DevicePaired, Option<DiscoveryKey>), DialError> {
        let connection = self.dial_paired(hub, &[PAIR_ALPN], false).await?.connection;
        let (mut send, mut recv) = connection.open_bi().await.map_err(|e| dial_error(&e))?;
        connection_iroh::write_frame(&mut send, request).await?;
        let outcome = connection_iroh::read_frame::<Outcome<DevicePaired>>(&mut recv).await;
        let result = match outcome {
            Ok(Outcome::Response(paired)) => {
                // A missing discovery key cannot undo approval. The code has already been consumed.
                let key =
                    if request.discovery && paired.discovery { DiscoveryKey::derive(&connection).ok() } else { None };
                Ok((paired, key))
            }
            Ok(Outcome::Error(refused)) => Err(DialError::Refused(refused.message)),
            Err(error) => Err(error.into()),
        };
        connection.close(0u32.into(), b"paired");
        result
    }

    /// What closes this endpoint once nothing else holds it, for a connection that outlives this.
    pub fn closer(&self) -> Closer {
        Closer::new(self.0.clone())
    }

    /// Closes the endpoint if nothing else holds it.
    pub async fn let_go(self) {
        if let Some(dialer) = Arc::into_inner(self.0) {
            dialer.close().await;
        }
    }

    /// Starts closing if nothing else holds the endpoint and waits up to `within` for shutdown to finish.
    pub async fn let_go_within(self, within: Duration) {
        if let Some(dialer) = Arc::into_inner(self.0) {
            dialer.close_within(within).await;
        }
    }

    async fn dial_paired(&self, hub: &HubAddress, alpns: &[&[u8]], searching: bool) -> Result<IrohDialed, DialError> {
        let (addr, options) = hub_dial_target(hub, searching)?;
        self.0.dial(addr, alpns, options).await.map_err(iroh_dial_error)
    }
}

fn shared_key(spec: EndpointSpec, attach_lookup: bool) -> (Arc<Dialer>, Searches) {
    let key = spec.key.public();
    let mut slots = SHARED.lock();
    slots.retain(|_, (weak, _)| weak.strong_count() > 0);
    if let Some((weak, searches)) = slots.get(&key)
        && let Some(dialer) = weak.upgrade()
    {
        return (dialer, searches.clone());
    }
    let searches = Searches::default();
    let dialer = Arc::new(Dialer::new_lazy_with_lookup(spec, attach_lookup, searches.clone()));
    slots.insert(key, (Arc::downgrade(&dialer), searches.clone()));
    (dialer, searches)
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    use connection_iroh::{
        AddressLookup as _, BindEndpoint, Connection, Endpoint, EndpointBinder, OnListenerRebound, RecoveringListener,
        SecretKey, TransportError,
    };
    use protocol::dialing::ClientProtocol;

    use super::*;

    /// A hub with no relay, which binding for asks nothing of.
    fn a_hub() -> HubAddress {
        let key = SecretKey::generate().public().to_string();
        HubAddress { key, relay: None, direct: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 9))] }
    }

    struct TestHubBinder {
        key: SecretKey,
        alpn: Vec<u8>,
    }

    impl BindEndpoint for TestHubBinder {
        type Error = TransportError;

        async fn bind(&self, binder: &EndpointBinder) -> Result<Endpoint, Self::Error> {
            binder
                .bind(EndpointSpec {
                    key: self.key.clone(),
                    sockets: BindSockets::Loopback(0),
                    relay: RelayMode::Disabled,
                    alpns: vec![self.alpn.clone()],
                    silent_within: None,
                    portmapper: false,
                })
                .await
        }
    }

    struct NoopRebound;

    impl OnListenerRebound for NoopRebound {
        async fn on_rebound(&self, _endpoint: &Endpoint) {}
    }

    async fn loopback_server(alpn: &[u8]) -> (RecoveringListener<TestHubBinder, NoopRebound>, HubAddress) {
        let listener =
            RecoveringListener::bind(TestHubBinder { key: SecretKey::generate(), alpn: alpn.to_vec() }, NoopRebound)
                .await
                .unwrap();
        let addr = listener.current_endpoint().unwrap().addr();
        let hub = HubAddress { key: addr.id.to_string(), relay: None, direct: addr.ip_addrs().copied().collect() };
        (listener, hub)
    }

    async fn accept_one(server: &RecoveringListener<TestHubBinder, NoopRebound>) -> Connection {
        waiting::task::for_signal("incoming connection", server.accept()).await.unwrap().await.unwrap()
    }

    fn current(endpoint: &PairedEndpoint) -> Arc<Endpoint> {
        endpoint.0.current_endpoint_for_test().unwrap()
    }

    #[tokio::test]
    async fn a_key_has_one_endpoint_while_anything_holds_it_and_a_new_one_after() {
        let key = ClientKey::make();
        let first = PairedEndpoint::of(&key, Route::Any, &a_hub()).await.unwrap();
        let again = PairedEndpoint::of(&key, Route::Any, &a_hub()).await.unwrap();
        let another_key = PairedEndpoint::of(&ClientKey::make(), Route::Any, &a_hub()).await.unwrap();
        let (closed, connection) = (current(&first).closed(), first.closer());

        assert!(current(&first).same_instance(&current(&again)));
        assert!(!current(&first).same_instance(&current(&another_key)));
        first.let_go().await;
        again.let_go().await;
        assert!(!connection.is_closed_for_test(), "closed under a connection that holds it");
        connection.close().await;
        waiting::task::for_signal("endpoint to close once nothing held it", closed).await;
        let next = PairedEndpoint::of(&key, Route::Any, &a_hub()).await.unwrap();
        assert!(!current(&next).is_closed());

        next.let_go().await;
        another_key.let_go().await;
    }

    #[tokio::test]
    async fn a_stopped_cached_endpoint_is_retired_and_not_reused_while_another_reference_survives() {
        let key = ClientKey::make();
        let first = PairedEndpoint::of(&key, Route::Any, &a_hub()).await.unwrap();
        let surviving = first.closer();
        let dead = current(&first);

        // Simulate `noq` driver_lost while `iroh::Endpoint::is_closed()` is still false.
        dead.mark_driver_stopped_for_test();
        let next = PairedEndpoint::of(&key, Route::Any, &a_hub()).await.unwrap();

        assert!(!current(&next).same_instance(&dead), "dead cached endpoint was reused");
        assert!(dead.is_closed(), "dead endpoint was not retired before replacement bound");
        assert!(current(&next).is_usable());
        first.let_go().await;
        surviving.close().await;
        next.let_go().await;
    }

    #[tokio::test]
    async fn a_surviving_handle_uses_an_independently_rebuilt_endpoint_sharing_discovery() {
        let (server, hub) = loopback_server(ClientProtocol::V6.alpn()).await;
        let key = ClientKey::make();
        let first = PairedEndpoint::of(&key, Route::Any, &hub).await.unwrap();
        let surviving_handle = PairedEndpoint::of(&key, Route::Any, &hub).await.unwrap();
        let surviving_closer = first.closer();
        let dead = current(&first);
        assert!(dead.same_instance(&current(&surviving_handle)));

        dead.simulate_driver_stop().await;

        // An independent `PairedEndpoint::of` rebuilds the per-key dialer while `surviving_closer` still holds the
        // slot.
        let rebuilt = PairedEndpoint::of(&key, Route::Any, &hub).await.unwrap();
        let replacement = current(&rebuilt);
        assert!(!replacement.same_instance(&dead));

        // A discovery registration created through `surviving_handle` is visible on `rebuilt`'s shared `Searches`.
        let remote_id = SecretKey::generate().public();
        let discovery = surviving_handle.1.begin(remote_id, DiscoveryKey::from_bytes([7; 32]));
        assert!(rebuilt.1.resolve(remote_id).is_some());
        drop(discovery);

        let (negotiated, accepted) = tokio::join!(
            waiting::task::for_signal(
                "surviving handle to negotiate",
                surviving_handle.negotiate(&hub, Offer::Control)
            ),
            accept_one(&server),
        );
        let negotiated = negotiated.unwrap();
        assert!(current(&surviving_handle).same_instance(&replacement), "handle replaced the newer generation");
        assert_eq!(accepted.remote_id(), replacement.id());

        let (_, closer) = negotiated.into_parts();
        closer.close().await;
        rebuilt.let_go().await;
        surviving_handle.let_go().await;
        first.let_go().await;
        surviving_closer.close().await;
        server.close().await;
    }

    #[tokio::test]
    async fn an_ordinary_peer_failure_keeps_the_shared_endpoint_alive() {
        let key = ClientKey::make();
        let unreachable = a_hub();
        let endpoint = PairedEndpoint::of(&key, Route::Any, &unreachable).await.unwrap();
        let before = current(&endpoint);

        let failed = endpoint.dial(&unreachable).await;

        assert!(failed.is_err());
        assert!(current(&endpoint).same_instance(&before));
        assert!(before.is_usable());
        endpoint.let_go().await;
    }

    #[tokio::test]
    async fn a_stopped_companion_fails_without_rebinding_while_new_lookups_replace_the_endpoint() {
        let (server, hub) = loopback_server(ClientProtocol::V7.alpn()).await;
        let key = ClientKey::make();
        let endpoint = PairedEndpoint::of(&key, Route::Any, &hub).await.unwrap();
        let dead = current(&endpoint);

        let (negotiated, _accepted) = tokio::join!(endpoint.negotiate(&hub, Offer::Application), accept_one(&server));
        let (Selected::Application { companion, .. }, closer) = negotiated.unwrap().into_parts() else {
            panic!("expected application connection");
        };

        // Mark stopped without closing `iroh::Endpoint`; the pinned companion must fail rather than rebind.
        dead.mark_driver_stopped_for_test();
        assert!(matches!(companion.dial().await, Err(DialError::Transport(_))));

        // A new lookup replaces and retires the stopped endpoint.
        let next = PairedEndpoint::of(&key, Route::Any, &hub).await.unwrap();
        assert!(!current(&next).same_instance(&dead));
        assert!(dead.is_closed());

        next.let_go().await;
        endpoint.let_go().await;
        closer.close().await;
        server.close().await;
    }
}
