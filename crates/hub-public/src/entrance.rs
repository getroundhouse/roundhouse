use std::convert::Infallible;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use connection_iroh::{
    BindEndpoint, BindSockets, Endpoint, EndpointBinder, EndpointSpec, Incoming, OnListenerRebound, RecoveringListener,
    RelayMode, SecretKey, TransportError,
};
use http_body_util::Empty;
use hyper::body::{Bytes, Incoming as Body};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rustls::ServerConfig;
use rustls::crypto::aws_lc_rs;
use rustls::version::{TLS12, TLS13};
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, warn};

use crate::own_names::OwnNames;

/// The hub limits connections itself, since anyone can dial it without the gateway.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    /// How long one connection lasts.
    pub(crate) within: Duration,
    pub(crate) at_once: usize,
}

impl Limits {
    pub(crate) const DEFAULT: Self = Self {
        // What the gateway allows.
        within: Duration::from_mins(1),
        // Far more than reading a few small files takes, and few enough to be no burden on the hub's machine.
        at_once: 64,
    };
}

/// Where the gateway brings HTTPS for the hub, until it's closed.
pub(crate) struct Entrance {
    pub(crate) listener: Arc<RecoveringListener<Binder, SaysSo>>,
    names: Arc<OwnNames>,
    /// Ends as this is dropped, with the connections it's answering.
    _accepting: JoinSet<()>,
}

impl Entrance {
    pub(crate) async fn open(
        key: SecretKey,
        relays: RelayMode,
        names: OwnNames,
        limits: Limits,
    ) -> Result<Self, Unopened> {
        let names = Arc::new(names);
        let mut tls = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            // With only 1.3, AWS can't check the certificate the usual way.
            .with_protocol_versions(&[&TLS13, &TLS12])?
            .with_no_client_auth()
            .with_cert_resolver(names.clone());
        tls.alpn_protocols = vec![b"http/1.1".to_vec()];
        let listener = Arc::new(RecoveringListener::bind(Binder { key, relays }, SaysSo).await?);
        let mut accepting = JoinSet::new();
        accepting.spawn(accept(listener.clone(), TlsAcceptor::from(Arc::new(tls)), limits));
        Ok(Self { listener, names, _accepting: accepting })
    }

    pub(crate) fn names(&self) -> &OwnNames {
        &self.names
    }

    pub(crate) async fn close(self) {
        self.listener.close().await;
    }
}

#[derive(thiserror::Error, Debug)]
pub(crate) enum Unopened {
    #[error(transparent)]
    Tls(#[from] rustls::Error),
    #[error(transparent)]
    Endpoint(#[from] TransportError),
}

pub(crate) struct Binder {
    key: SecretKey,
    relays: RelayMode,
}

impl BindEndpoint for Binder {
    type Error = TransportError;

    async fn bind(&self, binder: &EndpointBinder) -> Result<Endpoint, TransportError> {
        let spec = EndpointSpec {
            key: self.key.clone(),
            // An endpoint tells whoever dials it each address it has, and a stranger with the hub's address could find
            // the endpoint that clients and workers dial there.
            sockets: BindSockets::RelayOnly,
            relay: self.relays.clone(),
            alpns: vec![public_address::ALPN.to_vec()],
            transport: Some(connection_iroh::public_address_transport(1)),
            portmapper: false,
        };
        binder.bind(spec).await
    }
}

pub(crate) struct SaysSo;

impl OnListenerRebound for SaysSo {
    async fn on_rebound(&self, _: &Endpoint) {
        warn!(name: "public_address.rebound", "The public address's endpoint stopped, so it bound another with the same key");
    }
}

async fn accept(listener: Arc<RecoveringListener<Binder, SaysSo>>, tls: TlsAcceptor, limits: Limits) {
    let mut answering = JoinSet::new();
    while let Some(incoming) = listener.accept().await {
        while answering.try_join_next().is_some() {}
        if answering.len() >= limits.at_once {
            incoming.refuse();
            continue;
        }
        let tls = tls.clone();
        answering.spawn(async move {
            if let Ok(Err(error)) = timeout(limits.within, answer(incoming, tls)).await {
                debug!(name: "public_address.connection_failed", %error, "A connection to the public address failed");
            }
        });
    }
}

async fn answer(incoming: Incoming, tls: TlsAcceptor) -> io::Result<()> {
    let connection = incoming.await.map_err(io::Error::other)?;
    let (send, recv) = connection.accept_bi().await.map_err(io::Error::other)?;
    let client = tls.accept(tokio::io::join(recv, send)).await?;
    http1::Builder::new()
        .serve_connection(TokioIo::new(client), service_fn(respond))
        .await
        .map_err(io::Error::other)?;
    // The gateway closes it once it has everything, which closing it here could cut off.
    connection.closed().await;
    Ok(())
}

/// The hub has no service yet. The first is what AWS reads, as `docs/decisions/aws-trusts-the-hub.md` plans.
async fn respond(_: Request<Body>) -> Result<Response<Empty<Bytes>>, Infallible> {
    let mut response = Response::new(Empty::new());
    *response.status_mut() = StatusCode::NOT_FOUND;
    Ok(response)
}
