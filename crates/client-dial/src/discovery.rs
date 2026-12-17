//! Keep the same generation from the start of a dial through any key it saves after enrollment.

use std::sync::Arc;

use client_core::{ClientError, Result};
use client_endpoint::{ClientKey, DiscoveryKey, DiscoveryKeys, DiscoveryUnavailable, Pairing};
use protocol::model::HubKey;

pub(super) struct Discovery(Option<(Arc<dyn DiscoveryKeys>, Pairing)>);

impl Discovery {
    pub(super) fn for_hub(key: &ClientKey, hub: &HubKey) -> Result<Self> {
        let Some(store) = key.discovery_keys() else { return Ok(Self(None)) };
        let Some(pairing) = key.pairing(hub).filter(|p| p.hub() == hub && p.is_current()) else {
            return Err(ClientError::Disconnected);
        };
        Ok(Self(Some((store, pairing))))
    }

    pub(super) fn enabled(&self) -> bool {
        self.0.is_some()
    }

    pub(super) fn read(&self) -> Result<Option<DiscoveryKey>> {
        let Some((store, pairing)) = &self.0 else { return Ok(None) };
        let key = store.read(pairing.hub()).map_err(no_key)?;
        self.check_current()?;
        Ok(key)
    }

    pub(super) fn check_current(&self) -> Result<()> {
        if self.0.as_ref().is_some_and(|(_, pairing)| !pairing.is_current()) {
            return Err(ClientError::Disconnected);
        }
        Ok(())
    }

    pub(super) fn paired(self, key: Option<&DiscoveryKey>) -> Result<()> {
        if let Some((store, pairing)) = self.0
            && !pairing.replace(&*store, key).map_err(no_key)?
        {
            return Err(ClientError::Disconnected);
        }
        Ok(())
    }

    pub(super) fn enrolled(&self, key: &DiscoveryKey) -> Result<()> {
        if let Some((store, pairing)) = &self.0 {
            pairing.update(&**store, Some(key)).map_err(no_key)?;
        }
        self.check_current()
    }
}

fn no_key(DiscoveryUnavailable(error): DiscoveryUnavailable) -> ClientError {
    ClientError::NoKey(error.to_string())
}
