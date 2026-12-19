use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use connection_iroh::SecretKey;
use protocol::model::HubKey;

use crate::{DialError, DiscoveryKey, Pairing, Pairings};

/// The store couldn't read or update an entry. Only a successful read can establish that a key is absent.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct DiscoveryUnavailable(pub Box<dyn std::error::Error + Send + Sync>);

/// Accessed only from a blocking thread. An app reports a store failure before continuing.
pub trait DiscoveryKeys: Send + Sync {
    fn read(&self, hub: &HubKey) -> Result<Option<DiscoveryKey>, DiscoveryUnavailable>;
    fn set(&self, hub: &HubKey, key: Option<&DiscoveryKey>) -> Result<(), DiscoveryUnavailable>;
}

/// Each kind of client keeps it its own way, such as the app in the system's credential store, so this makes no file.
#[derive(Clone)]
pub struct ClientKey(SecretKey, Option<Credentials>);

#[derive(Clone)]
struct Credentials {
    store: Arc<dyn DiscoveryKeys>,
    scope: Scope,
}

#[derive(Clone)]
enum Scope {
    Device(Arc<Pairings>),
    Link(Pairing),
}

impl ClientKey {
    #[must_use]
    pub fn make() -> Self {
        Self(SecretKey::generate(), None)
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0.to_bytes())
    }

    pub fn from_text(text: &str) -> Result<Self, DialError> {
        let bytes: [u8; 32] = URL_SAFE_NO_PAD
            .decode(text.trim())
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(DialError::NotAClientKey)?;
        Ok(Self(SecretKey::from_bytes(&bytes), None))
    }

    #[must_use]
    pub fn with_discovery_keys(mut self, keys: Arc<dyn DiscoveryKeys>) -> Self {
        self.1 = Some(Credentials { store: keys, scope: Scope::Device(Arc::default()) });
        self
    }

    /// A link created before the store is opened already knows which pairing it belongs to.
    #[must_use]
    pub fn for_pairing(mut self, pairing: Pairing) -> Self {
        if let Some(credentials) = &mut self.1 {
            credentials.scope = Scope::Link(pairing);
        }
        self
    }

    pub fn pairing(&self, hub: &HubKey) -> Option<Pairing> {
        Some(match &self.1.as_ref()?.scope {
            Scope::Device(pairings) => pairings.current(hub),
            Scope::Link(pairing) => pairing.clone(),
        })
    }

    pub fn discovery_keys(&self) -> Option<Arc<dyn DiscoveryKeys>> {
        self.1.as_ref().map(|credentials| credentials.store.clone())
    }

    #[must_use]
    pub fn public(&self) -> String {
        self.0.public().to_string()
    }

    pub(crate) fn secret(&self) -> SecretKey {
        self.0.clone()
    }
}

impl std::fmt::Debug for ClientKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ClientKey({})", self.public())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_key_is_kept_as_text_and_read_back() {
        let key = ClientKey::make();

        let again = ClientKey::from_text(&format!("{}\n", key.to_text())).unwrap();

        assert_eq!(again.public(), key.public());
        assert!(ClientKey::from_text("not a key").is_err());
    }
}
