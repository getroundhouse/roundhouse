use std::io;
use std::net::Ipv4Addr;
use std::sync::Arc;

use connection_iroh::{
    BindSockets, Connection, DialError, DialOptions, Dialer, EndpointAddr, EndpointId, EndpointSpec, RelayMode,
    RelayUrl, SecretKey,
};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore, SupportedProtocolVersion};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio_rustls::TlsConnector;

/// Dials hubs as the gateway does, by their keys alone, through a relay on this machine.
pub(super) struct Gateway {
    pub(super) relays: RelayMode,
    url: RelayUrl,
    dialer: Dialer,
    _relay: Server,
}

impl Gateway {
    pub(super) async fn start() -> Self {
        let mut config = ServerConfig::default();
        config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
        let relay = Server::spawn(config).await.unwrap();
        let url: RelayUrl = format!("http://{}", relay.http_addr().unwrap()).parse().unwrap();
        let relays = RelayMode::Custom(url.clone().into());
        let spec = EndpointSpec {
            key: SecretKey::generate(),
            sockets: BindSockets::Loopback(0),
            relay: relays.clone(),
            alpns: Vec::new(),
            transport: None,
            portmapper: false,
        };
        Self { relays, url, dialer: Dialer::bind(spec).await.unwrap(), _relay: relay }
    }

    pub(super) async fn dial(&self, hub: EndpointId) -> Result<Connection, DialError> {
        let hub = EndpointAddr::new(hub).with_relay_url(self.url.clone());
        let options = DialOptions { within: Some(waiting::LIMIT / 20), ..DialOptions::default() };
        Ok(self.dialer.dial(hub, &[public_address::ALPN], options).await?.connection)
    }

    /// Dials until the hub is there, which is once it has reached the relay.
    pub(super) async fn reach(&self, hub: EndpointId) -> Connection {
        waiting::task::wait_ok_async(|| self.dial(hub)).await
    }
}

/// Asks `hostname` for a page over TLS, as someone who trusts `root` alone. Returns the certificate it showed, and its
/// answer up to when the hub had no more to send.
pub(super) async fn get(
    connection: &Connection,
    hostname: &str,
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
    let (send, recv) = connection.open_bi().await?;
    let name = ServerName::try_from(hostname.to_owned()).unwrap();
    let mut hub = TlsConnector::from(Arc::new(config)).connect(name, tokio::io::join(recv, send)).await?;
    let shown = hub.get_ref().1.peer_certificates().unwrap()[0].clone();
    hub.write_all(format!("GET / HTTP/1.1\r\nHost: {hostname}\r\nConnection: close\r\n\r\n").as_bytes()).await?;
    let mut answer = String::new();
    hub.read_to_string(&mut answer).await?;
    Ok((shown, answer))
}
