//! Private `iroh::Endpoint` boundary: spec types, single [`DialError`], and opaque [`Endpoint`] exposing only
//! read-only metadata publicly while keeping `bind`, `accept`, `connect`, `close`, and `retire` crate-private.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use iroh::endpoint::{
    Builder, ConnectOptions, ConnectWithOptsError, ConnectingError, Connection, Endpoint as IrohEndpoint,
    EndpointClosed, Incoming, PortmapperConfig, QuicConnectError, QuicTransportConfig, presets,
};
use iroh::{EndpointAddr, EndpointId, RelayMode, SecretKey, Watcher};
use tokio::sync::watch;

use crate::{TransportError, no_relay_transport};

/// Socket layout for binding an endpoint inside `connection-iroh`.
#[derive(Clone, Debug)]
pub enum BindSockets {
    /// IPv4 loopback only (`127.0.0.1:port`), with `0` for an OS ephemeral port.
    Loopback(u16),
    /// IPv4 unspecified (`0.0.0.0:port`) plus an optional mapped external address.
    Network { port: u16, external: Option<SocketAddr> },
    /// Both IPv4 and IPv6 on one shared port so DNS-SD advertises one port for both families.
    DualStack(u16),
    /// Relay-only, with no IP transports (used by relay-only tests).
    #[cfg(any(test, feature = "testing"))]
    RelayOnly,
}

impl BindSockets {
    pub(crate) fn is_fixed_port(&self) -> bool {
        matches!(self, Self::Network { port, .. } if *port != 0)
    }
}

/// Configuration for binding an endpoint through [`crate::Dialer`] or [`crate::EndpointBinder`].
#[derive(Clone, Debug)]
pub struct EndpointSpec {
    pub key: SecretKey,
    pub sockets: BindSockets,
    pub relay: RelayMode,
    pub alpns: Vec<Vec<u8>>,
    /// `None` for iroh's defaults.
    pub transport: Option<QuicTransportConfig>,
    pub portmapper: bool,
}

/// Options for a dial attempt.
#[derive(Clone, Debug, Default)]
pub struct DialOptions {
    /// Per-connection idle/keep-alive config for direct (no-relay) connections.
    pub silent_within: Option<Duration>,
    /// Overall timeout for the dial attempt (including any recovery and retry).
    pub within: Option<Duration>,
}

/// Unified outcome error for dialing through [`crate::Dialer`] or [`crate::Companion`]. Preserves `iroh` cause chains
/// so callers can still distinguish peer refusals (`NotListed`, `NoSharedProtocol`) from local stops or timeouts.
#[derive(thiserror::Error, Debug)]
pub enum DialError {
    #[error("the endpoint was closed")]
    Closed,
    #[error(transparent)]
    Bind(TransportError),
    #[error("the local endpoint stopped: {0}")]
    Stopped(String),
    #[error(transparent)]
    Connect(#[from] ConnectWithOptsError),
    #[error(transparent)]
    Connecting(#[from] ConnectingError),
    #[error("no handshake within {0:?}")]
    TimedOut(Duration),
    #[error(transparent)]
    Transport(#[from] TransportError),
}

pub(crate) enum AcceptOutcome {
    Incoming(Box<Incoming>),
    EndpointStopped,
    Closed,
}

/// Opaque handle to a bound `iroh::Endpoint`. Publicly exposes only read-only metadata; dialing, accepting, and
/// shutdown stay private to `connection-iroh`'s recovery owners.
pub struct Endpoint {
    inner: IrohEndpoint,
    closed: AtomicBool,
    stopped: AtomicBool,
    pub(crate) shutdown: OnceLock<watch::Receiver<()>>,
}

impl Endpoint {
    #[must_use]
    pub fn id(&self) -> EndpointId {
        self.inner.id()
    }

    #[must_use]
    pub fn addr(&self) -> EndpointAddr {
        self.inner.addr()
    }

    #[must_use]
    pub fn bound_sockets(&self) -> Vec<SocketAddr> {
        self.inner.bound_sockets()
    }

    pub async fn online(&self) {
        self.inner.online().await;
    }

    pub fn watch_addr(&self) -> impl Watcher<Value = EndpointAddr> + use<> {
        self.inner.watch_addr()
    }

    #[must_use]
    pub fn closed(&self) -> EndpointClosed {
        self.inner.closed()
    }

    #[must_use]
    pub fn is_usable(&self) -> bool {
        !self.closed.load(Ordering::Acquire) && !self.stopped.load(Ordering::Acquire) && !self.inner.is_closed()
    }

    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire) || self.inner.is_closed()
    }

    #[must_use]
    pub fn same_instance(self: &Arc<Self>, other: &Arc<Self>) -> bool {
        Arc::ptr_eq(self, other)
    }

    /// Shuts down the inner `iroh::Endpoint` without marking intentional close, simulating a driver stop in tests.
    #[cfg(any(test, feature = "testing"))]
    pub async fn simulate_driver_stop(&self) {
        self.inner.close().await;
    }

    /// Marks the endpoint stopped without closing `iroh::Endpoint`, reproducing `noq`'s `driver_lost` state where
    /// `iroh::Endpoint::is_closed()` remains `false`.
    #[cfg(any(test, feature = "testing"))]
    pub fn mark_driver_stopped_for_test(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    pub(crate) async fn bind(builder: Builder) -> Result<Self, TransportError> {
        let inner = builder.bind().await.map_err(|e| TransportError::Bind(format!("{e:#}")))?;
        Ok(Self { inner, closed: AtomicBool::new(false), stopped: AtomicBool::new(false), shutdown: OnceLock::new() })
    }

    pub(crate) async fn accept(&self) -> AcceptOutcome {
        if self.closed.load(Ordering::Acquire) {
            return AcceptOutcome::Closed;
        }
        match self.inner.accept().await {
            Some(incoming) => AcceptOutcome::Incoming(Box::new(incoming)),
            None if self.closed.load(Ordering::Acquire) => AcceptOutcome::Closed,
            None => {
                self.stopped.store(true, Ordering::Release);
                AcceptOutcome::EndpointStopped
            }
        }
    }

    pub(crate) async fn connect(
        &self,
        addr: EndpointAddr,
        alpns: &[&[u8]],
        options: DialOptions,
    ) -> Result<Connection, DialError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(DialError::Closed);
        }
        if self.stopped.load(Ordering::Acquire) {
            return Err(DialError::Stopped("already stopped".into()));
        }
        let Some((&first, rest)) = alpns.split_first() else {
            return Err(DialError::Transport(TransportError::Dial("no ALPN offered".into())));
        };
        let mut connect_opts = ConnectOptions::new();
        if let Some(silent_within) = options.silent_within {
            connect_opts = connect_opts.with_transport_config(no_relay_transport(silent_within)?);
        }
        if !rest.is_empty() {
            connect_opts = connect_opts.with_additional_alpns(rest.iter().map(|alpn| alpn.to_vec()).collect());
        }
        let attempt = async {
            let connecting = match self.inner.connect_with_opts(addr, first, connect_opts).await {
                Ok(connecting) => connecting,
                Err(error) => return Err(self.classify_connect_opts(error)),
            };
            connecting.await.map_err(|error| self.classify_connecting(error))
        };
        let Some(within) = options.within else {
            return attempt.await;
        };
        match tokio::time::timeout(within, attempt).await {
            Ok(result) => result,
            Err(_) if self.closed.load(Ordering::Acquire) => Err(DialError::Closed),
            Err(_) => Err(DialError::TimedOut(within)),
        }
    }

    fn classify_connect_opts(&self, error: ConnectWithOptsError) -> DialError {
        if self.closed.load(Ordering::Acquire) {
            return DialError::Closed;
        }
        if connect_opts_stopped(&error) {
            self.stopped.store(true, Ordering::Release);
            DialError::Stopped(error.to_string())
        } else if self.stopped.load(Ordering::Acquire) {
            DialError::Stopped(error.to_string())
        } else {
            DialError::Connect(error)
        }
    }

    fn classify_connecting(&self, error: ConnectingError) -> DialError {
        if self.closed.load(Ordering::Acquire) {
            return DialError::Closed;
        }
        if matches!(error, ConnectingError::InternalConsistencyError { .. }) {
            self.stopped.store(true, Ordering::Release);
            DialError::Stopped(error.to_string())
        } else if self.stopped.load(Ordering::Acquire) {
            DialError::Stopped(error.to_string())
        } else {
            DialError::Connecting(error)
        }
    }

    /// Starts detached shutdown at most once and returns a durable receiver whose channel closes only after
    /// `iroh::Endpoint::close()` finishes and drops its endpoint handle (required for fixed-port reuse).
    fn start_shutdown(&self) -> watch::Receiver<()> {
        self.shutdown
            .get_or_init(|| {
                let (tx, rx) = watch::channel(());
                let endpoint = self.inner.clone();
                tokio::spawn(async move {
                    endpoint.close().await;
                    drop(endpoint);
                    drop(tx);
                });
                rx
            })
            .clone()
    }

    pub(crate) fn start_close(&self) -> watch::Receiver<()> {
        self.closed.store(true, Ordering::Release);
        self.start_shutdown()
    }

    pub(crate) async fn close(&self) {
        let _ = self.start_close().changed().await;
    }

    /// Closes a stopped endpoint in a detached task without marking intentional close, so cancelling a caller's
    /// timeout never aborts shutdown mid-way and surviving handles still see `DialError::Stopped`.
    pub(crate) async fn retire(&self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.start_shutdown().changed().await;
    }
}

/// Matches `connect_with_opts` errors meaning this local `iroh::Endpoint` can no longer open connections.
pub(crate) fn connect_opts_stopped(error: &ConnectWithOptsError) -> bool {
    matches!(
        error,
        ConnectWithOptsError::EndpointClosed { .. }
            | ConnectWithOptsError::InternalConsistencyError { .. }
            | ConnectWithOptsError::Noq { source: QuicConnectError::EndpointStopping, .. }
    )
}

pub(crate) fn build_spec(spec: EndpointSpec) -> Result<Builder, TransportError> {
    let mut builder = IrohEndpoint::builder(presets::Minimal).secret_key(spec.key).relay_mode(spec.relay);
    if !spec.portmapper {
        builder = builder.portmapper_config(PortmapperConfig::Disabled);
    }
    if !spec.alpns.is_empty() {
        builder = builder.alpns(spec.alpns);
    }
    if let Some(transport) = spec.transport {
        builder = builder.transport_config(transport);
    }
    let builder = match spec.sockets {
        BindSockets::Loopback(port) => {
            builder.clear_ip_transports().bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        }
        BindSockets::Network { port, external } => {
            let mut bound = builder.bind_addr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port))).map_err(bind_err)?;
            if let Some(external) = external {
                bound = bound.external_addr(external);
            }
            return Ok(bound);
        }
        BindSockets::DualStack(port) => dual_stack_sockets(builder, port),
        #[cfg(any(test, feature = "testing"))]
        BindSockets::RelayOnly => return Ok(builder.clear_ip_transports()),
    };
    builder.map_err(bind_err)
}

fn bind_err(error: impl std::fmt::Display) -> TransportError {
    TransportError::Bind(error.to_string())
}

/// DNS-SD gives both address families one port. Asking iroh for port zero twice would pick two independent ports. Let
/// the OS choose one, then require both binds wherever IPv6 works.
fn dual_stack_sockets(builder: Builder, port: u16) -> Result<Builder, iroh::endpoint::InvalidSocketAddr> {
    let builder = builder.clear_ip_transports();
    let Ok(free) = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)).and_then(|probe| probe.local_addr()) else {
        return builder.bind_addr((Ipv4Addr::UNSPECIFIED, port));
    };
    let port = if port == 0 { free.port() } else { port };
    builder.bind_addr((Ipv4Addr::UNSPECIFIED, port))?.bind_addr((Ipv6Addr::UNSPECIFIED, port))
}
