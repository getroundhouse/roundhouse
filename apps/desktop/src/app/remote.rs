//! A hub on another machine that the app has paired with, which it dials by its key, as `docs/decisions/clients-dial-the-hub.md`
//! says, or one it paired with in a build before, with a token, which it can only ask to pair again.

use client_dial::PairedHub;
use protocol::model::DeviceId;

/// A paired hub, as a view of the app keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Remote {
    /// Paired by key. The app dials it with its own key, which the hub lists.
    ByKey(PairedHub),
    /// Paired with a token, as a build before this one did, and the hub no longer takes one. Nothing about it reaches the
    /// hub: the app shows its Pair again prompt in place of connecting.
    ByToken { name: String, id: String },
}

impl Remote {
    pub fn name(&self) -> &str {
        match self {
            Self::ByKey(hub) => &hub.hub_name,
            Self::ByToken { name, .. } => name,
        }
    }

    /// Which hub it is, for the app's views, its settings and what it remembers of it: its key, or, for one paired with a
    /// token, the fingerprint of the certificate it was paired by.
    pub fn id(&self) -> &str {
        match self {
            Self::ByKey(hub) => &hub.hub_key,
            Self::ByToken { id, .. } => id,
        }
    }

    /// This device as the hub lists it, for a hub paired by key.
    pub fn device(&self) -> Option<&DeviceId> {
        match self {
            Self::ByKey(hub) => Some(&hub.device_id),
            Self::ByToken { .. } => None,
        }
    }
}
