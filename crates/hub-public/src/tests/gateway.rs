use std::io;
use std::sync::Arc;

use connection_iroh::{
    BindSockets, Connection, DialError, DialOptions, Dialer, EndpointAddr, EndpointId, EndpointSpec, SecretKey,
    TestRelay,
};
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore, SupportedProtocolVersion};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio_rustls::TlsConnector;

/// Dials hubs as the gateway does, by their keys alone, through a relay on this machine.
pub(super) struct Gateway {
    pub(super) relay: TestRelay,
    dialer: Dialer,
}

impl Gateway {
    pub(super) async fn start() -> Self {
        let relay = TestRelay::start().await.unwrap();
        let spec = EndpointSpec {
            key: SecretKey::generate(),
            sockets: BindSockets::Loopback(0),
            relay: relay.mode(),
            alpns: Vec::new(),
            transport: None,
            portmapper: false,
        };
        Self { relay, dialer: Dialer::bind(spec).await.unwrap() }
    }

    pub(super) async fn dial(&self, hub: EndpointId) -> Result<Connection, DialError> {
        let hub = EndpointAddr::new(hub).with_relay_url(self.relay.url().parse().unwrap());
        let options = DialOptions { within: Some(waiting::LIMIT / 20), ..DialOptions::default() };
        Ok(self.dialer.dial(hub, &[public_address::ALPN], options).await?.connection)
    }

    /// Dials until the hub is there, which is once it has reached the relay.
    pub(super) async fn reach(&self, hub: EndpointId) -> Connection {
        waiting::task::wait_ok_async(|| self.dial(hub)).await
    }
}

/// Asks for `address`, a hostname and perhaps a path, over TLS, as someone who trusts `root` alone. Returns the
/// certificate it showed, and its answer up to when the hub had no more to send.
pub(super) async fn get(
    connection: &Connection,
    address: &str,
    root: &CertificateDer<'static>,
    version: &'static SupportedProtocolVersion,
) -> io::Result<(CertificateDer<'static>, String)> {
    let mut roots = RootCertStore::empty();
    roots.add(root.clone()).unwrap();
    let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_protocol_versions(&[version])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let (hostname, path) = address.split_once('/').unwrap_or((address, ""));
    let (send, recv) = connection.open_bi().await?;
    let name = ServerName::try_from(hostname.to_owned()).unwrap();
    let mut hub = TlsConnector::from(Arc::new(config)).connect(name, tokio::io::join(recv, send)).await?;
    let shown = hub.get_ref().1.peer_certificates().unwrap()[0].clone();
    hub.write_all(format!("GET /{path} HTTP/1.1\r\nHost: {hostname}\r\nConnection: close\r\n\r\n").as_bytes()).await?;
    let mut answer = String::new();
    hub.read_to_string(&mut answer).await?;
    Ok((shown, answer))
}
