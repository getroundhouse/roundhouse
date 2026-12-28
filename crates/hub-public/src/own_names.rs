use std::sync::Arc;

use parking_lot::Mutex;
use public_address::HubName;
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;

/// Shows the hub's certificate only to a client that asks for one of the hub's hostnames. Another hub's record in
/// DNS could have this one's key.
#[derive(Debug)]
pub(crate) struct OwnNames {
    hub: HubName,
    domain: String,
    certificate: Mutex<Arc<CertifiedKey>>,
}

impl OwnNames {
    pub(crate) fn new(hub: HubName, domain: String, certificate: CertifiedKey) -> Self {
        Self { hub, domain, certificate: Mutex::new(Arc::new(certificate)) }
    }

    pub(crate) fn hub(&self) -> HubName {
        self.hub
    }

    /// Whether it's the hub's public address, rather than one of its services'.
    pub(crate) fn is_the_hubs(&self, hostname: &str) -> bool {
        hostname == self.hub.hostname(&self.domain)
    }

    /// For the connections from now on.
    pub(crate) fn show(&self, certificate: CertifiedKey) {
        *self.certificate.lock() = Arc::new(certificate);
    }
}

impl ResolvesServerCert for OwnNames {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let asked = HubName::in_hostname(hello.server_name()?, &self.domain)?;
        (asked == self.hub).then(|| self.certificate.lock().clone())
    }
}
