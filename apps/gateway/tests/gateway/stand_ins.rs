use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use connection_iroh::dns::DnsResolver;
use connection_iroh::{RelayMap, RelayUrl};
use iroh::endpoint::presets;
use iroh::{Endpoint, RelayMode};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{ClientConfig, RootCertStore, ServerConfig as TlsConfig};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::task::JoinSet;
use tokio_rustls::{TlsAcceptor, TlsConnector};

pub(crate) const DOMAIN: &str = "hubs.example";
pub(crate) const HUB: &str = "hqaceowa9oqbjgz56urj1573rou4hoxrc1p3gufr1scts6n1zbko";

/// The gateway, with a nameserver, a relay and one hub for it, until this is dropped.
pub(crate) struct Running {
    pub(crate) gateway: SocketAddr,
    /// Only the hub has its key.
    certificate: CertificateDer<'static>,
    _relay: Server,
    _tasks: JoinSet<()>,
}

impl Running {
    pub(crate) async fn start() -> Self {
        Self::with_hub(answer_questions).await
    }

    /// `hub` is what the hub does, given its endpoint and what ends TLS.
    pub(crate) async fn with_hub<F>(hub: impl FnOnce(Endpoint, TlsAcceptor) -> F) -> Self
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let mut config = ServerConfig::default();
        config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
        let relay = Server::spawn(config).await.unwrap();
        let relay_url: RelayUrl = format!("http://{}", relay.http_addr().unwrap()).parse().unwrap();

        let made = rcgen::generate_simple_self_signed([format!("*.{HUB}.{DOMAIN}")]).unwrap();
        let certificate = made.cert.der().clone();
        let key = PrivateKeyDer::try_from(made.signing_key.serialize_der()).unwrap();
        let tls = TlsConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate.clone()], key)
            .unwrap();
        // With no TLS, the relay can't tell an endpoint the address it's seen at, and asking takes seconds to fail.
        let relays = RelayMap::from_iter([connection_iroh::RelayConfig::new(relay_url.clone(), None)]);
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Custom(relays))
            .alpns(vec![public_address::ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        // The gateway finds it only through the relay, so it has to be there first.
        endpoint.online().await;

        let nameserver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let dns = DnsResolver::with_nameserver(nameserver.local_addr().unwrap());
        let hubs = gateway::Hubs::new(DOMAIN.to_owned(), relay_url, dns).await.unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let gateway = listener.local_addr().unwrap();

        let mut tasks = JoinSet::new();
        tasks.spawn(answer_lookups(nameserver, format!("iroh={}", endpoint.id())));
        tasks.spawn(hub(endpoint, TlsAcceptor::from(Arc::new(tls))));
        tasks.spawn(async move { match gateway::serve(listener, Arc::new(hubs)).await {} });
        Self { gateway, certificate, _relay: relay, _tasks: tasks }
    }

    /// Asks `hostname` something over TLS, trusting only the hub's certificate.
    pub(crate) async fn ask(&self, hostname: &str, question: &str) -> io::Result<String> {
        waiting::task::for_signal("the hub's answer", self.asking(hostname, question)).await
    }

    async fn asking(&self, hostname: &str, question: &str) -> io::Result<String> {
        let mut roots = RootCertStore::empty();
        roots.add(self.certificate.clone()).unwrap();
        let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let hostname = ServerName::try_from(hostname.to_owned()).unwrap();
        let client = TcpStream::connect(self.gateway).await?;
        let mut client = TlsConnector::from(Arc::new(config)).connect(hostname, client).await?;
        client.write_all(question.as_bytes()).await?;
        client.shutdown().await?;
        let mut answer = String::new();
        client.read_to_string(&mut answer).await?;
        Ok(answer)
    }
}

/// The hub, which ends TLS on each connection's stream.
async fn answer_questions(hub: Endpoint, tls: TlsAcceptor) {
    while let Some(incoming) = hub.accept().await {
        let connection = incoming.await.unwrap();
        let (send, recv) = connection.accept_bi().await.unwrap();
        let mut client = tls.accept(tokio::io::join(recv, send)).await.unwrap();
        let mut question = String::new();
        client.read_to_string(&mut question).await.unwrap();
        client.write_all(format!("the hub heard {question}").as_bytes()).await.unwrap();
        client.shutdown().await.unwrap();
        connection.closed().await;
    }
}

/// A nameserver with one TXT record, the hub's, which answers any other name with NXDOMAIN.
async fn answer_lookups(nameserver: UdpSocket, record: String) {
    let name: Vec<u8> = ["_roundhouse", HUB]
        .into_iter()
        .chain(DOMAIN.split('.'))
        .flat_map(|label| [&[u8::try_from(label.len()).unwrap()], label.as_bytes()].concat())
        .chain([0])
        .collect();
    let mut packet = [0; 1500];
    loop {
        let (length, from) = nameserver.recv_from(&mut packet).await.unwrap();
        // After a 12 byte header is the question: a name, which a zero ends, then its type and class.
        let end = 12 + packet[12..length].iter().position(|byte| *byte == 0).unwrap() + 1;
        let known = packet[12..end].eq_ignore_ascii_case(&name);
        let (code, answers) = if known { (0x80, 1) } else { (0x83, 0) };
        let mut reply = [&packet[..2], &[0x81, code, 0, 1, 0, answers, 0, 0, 0, 0], &packet[12..end + 4]].concat();
        if known {
            // The name in the question, TXT, IN and a minute's TTL.
            reply.extend([0xc0, 12, 0, 16, 0, 1, 0, 0, 0, 60]);
            let text = u8::try_from(record.len()).unwrap();
            reply.extend(u16::from(text + 1).to_be_bytes());
            reply.push(text);
            reply.extend(record.as_bytes());
        }
        nameserver.send_to(&reply, from).await.unwrap();
    }
}
