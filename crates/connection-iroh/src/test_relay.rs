use std::net::Ipv4Addr;

use iroh::{RelayMap, RelayMode, RelayUrl};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};

use crate::{TransportError, relay_config, relay_url};

/// A relay on this machine, for tests, until it's dropped.
pub struct TestRelay {
    url: RelayUrl,
    _server: Server,
}

impl TestRelay {
    pub async fn start() -> Result<Self, TransportError> {
        let mut config = ServerConfig::default();
        config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
        let server = Server::spawn(config).await.map_err(|e| TransportError::Bind(e.to_string()))?;
        let addr = server.http_addr().ok_or_else(|| TransportError::Bind("the relay has no address".to_owned()))?;
        Ok(Self { url: relay_url(&format!("http://{addr}"))?, _server: server })
    }

    #[must_use]
    pub fn url(&self) -> &str {
        self.url.as_str().trim_end_matches('/')
    }

    /// How an endpoint uses it.
    #[must_use]
    pub fn mode(&self) -> RelayMode {
        RelayMode::Custom(RelayMap::from_iter([relay_config(self.url.clone())]))
    }
}
