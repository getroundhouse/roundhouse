use std::time::Duration;

use connection_iroh::dns::{DnsError, DnsResolver};
use connection_iroh::{
    BindSockets, Connection, DialOptions, Dialer, EndpointAddr, EndpointId, EndpointSpec, QuicTransportConfig,
    RecvStream, RelayMode, RelayUrl, SecretKey, SendStream, TransportError,
};
use public_address::HubName;
use tokio::time::timeout;
use tracing::warn;

/// A lookup crosses the internet at most a few times, so one that takes longer than this has failed.
const LOOKED_UP_WITHIN: Duration = Duration::from_secs(3);

/// A hub that's awake answers in well under a second. A client waits this long to hear that one isn't.
const DIALED_WITHIN: Duration = Duration::from_secs(5);

/// Long enough for a packet to cross the internet, and short enough that a restart hardly waits.
const CLOSED_WITHIN: Duration = Duration::from_secs(1);

/// How much of a connection the gateway holds each way while the other side catches up. With every connection full,
/// that has to fit in a small machine's memory.
const WINDOW: u32 = 64 * 1024;

/// Finds hubs in DNS and dials them.
pub struct Hubs {
    domain: String,
    relay: RelayUrl,
    dns: DnsResolver,
    dialer: Dialer,
}

impl Hubs {
    /// Hubs named under `domain`, all reached through `relay`.
    pub async fn new(domain: String, relay: RelayUrl, dns: DnsResolver) -> Result<Self, TransportError> {
        let dialer = Dialer::bind(EndpointSpec {
            // Nothing recognizes the gateway by its key, so each start has a new one.
            key: SecretKey::generate(),
            sockets: BindSockets::Network { port: 0, external: None },
            relay: RelayMode::Custom(relay.clone().into()),
            alpns: Vec::new(),
            transport: Some(one_stream()),
            portmapper: false,
        })
        .await?;
        Ok(Self { domain, relay, dns, dialer })
    }

    /// The hub `hostname` is for, and the iroh key it has in DNS now. `None` when its address is off, or there's no
    /// such hub.
    pub(crate) async fn find(&self, hostname: &str) -> Option<(HubName, EndpointId)> {
        let hub = HubName::in_hostname(hostname, &self.domain)?;
        // The dot at the end keeps the resolver from trying the name under the machine's own domains.
        let record = format!("{}.", public_address::record_name(hub, &self.domain));
        match self.dns.lookup_txt(record, LOOKED_UP_WITHIN).await {
            Ok(mut texts) => texts.find_map(|text| public_address::iroh_key(&text.to_string())).map(|key| (hub, key)),
            Err(DnsError::NxDomain { .. }) => None,
            Err(error) => {
                warn!(name: "gateway.dns.failed", %error, "Couldn't look up a hub");
                None
            }
        }
    }

    /// Opens a stream to the hub with this key. It ends once the [`Connection`] is dropped.
    pub(crate) async fn dial(&self, key: EndpointId) -> anyhow::Result<(Connection, SendStream, RecvStream)> {
        let hub = EndpointAddr::new(key).with_relay_url(self.relay.clone());
        let stream = async {
            let connection = self.dialer.dial(hub, &[public_address::ALPN], DialOptions::default()).await?.connection;
            let (to_hub, from_hub) = connection.open_bi().await?;
            Ok((connection, to_hub, from_hub))
        };
        timeout(DIALED_WITHIN, stream).await?
    }

    /// Tells the hubs it's connected to that it's going, rather than leave them to notice.
    pub(crate) async fn close(&self) {
        self.dialer.close_within(CLOSED_WITHIN).await;
    }
}

/// A hub answers on the one stream the gateway opens. It can send nothing else, which the gateway would hold unread.
fn one_stream() -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(0u32.into())
        .max_concurrent_uni_streams(0u32.into())
        .datagram_receive_buffer_size(None)
        .stream_receive_window(WINDOW.into())
        .receive_window(WINDOW.into())
        .send_window(WINDOW.into())
        .build()
}

#[cfg(test)]
mod tests {
    use tokio::time::Instant;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_hub_that_doesnt_answer_is_given_up_on() {
        // Nothing listens on this port, so there's no relay either.
        let relay = "http://127.0.0.1:1".parse().unwrap();
        let hubs = Hubs::new("hubs.example".to_owned(), relay, DnsResolver::new()).await.unwrap();
        let began = Instant::now();

        let dialed = hubs.dial(SecretKey::generate().public()).await;

        assert!(dialed.is_err());
        assert!(began.elapsed() <= DIALED_WITHIN + Duration::from_millis(1), "it took {:?}", began.elapsed());
    }
}
