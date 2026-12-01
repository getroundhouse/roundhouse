//! The hubs the app has paired with, which it keeps in its settings. A hub paired by key keeps nothing secret: the app
//! dials it with its own key, which is in the system credential store beside the app's, and the hub's key is public.

use client_dial::PairedHub;
use gpui_kit::{App, AsyncApp, Window};
use protocol::model::DeviceId;
use protocol::pairing::Fingerprint;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::net::SocketAddr;

use super::{AppView, Remote, hubs};

/// A hub the app has paired with. What a build before this one kept, which paired with a token, has `fingerprint` and no
/// `hub_key`, which is how the app knows to ask it to pair again and not to dial it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SavedHub {
    pub(crate) name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) hub_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) relay: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) direct: Vec<SocketAddr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) device: Option<DeviceId>,
    /// Paired with a token, in a build before this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) hosts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fingerprint: Option<Fingerprint>,
}

impl SavedHub {
    pub(crate) fn of(hub: &PairedHub) -> Self {
        Self {
            name: hub.hub_name.clone(),
            hub_key: Some(hub.hub_key.clone()),
            relay: hub.relay.clone(),
            direct: hub.direct.clone(),
            device: Some(hub.device_id.clone()),
            hosts: Vec::new(),
            fingerprint: None,
        }
    }

    /// Which hub it is, as [`Remote::id`] says.
    pub(crate) fn id(&self) -> String {
        match (&self.hub_key, &self.fingerprint) {
            (Some(key), _) => key.clone(),
            (None, Some(fingerprint)) => fingerprint.as_str().to_string(),
            (None, None) => self.name.clone(),
        }
    }

    /// What the app dials, or, for a hub paired with a token, asks to pair again.
    pub(crate) fn remote(&self) -> Remote {
        match (&self.hub_key, &self.device) {
            (Some(hub_key), Some(device_id)) => Remote::ByKey(PairedHub {
                hub_name: self.name.clone(),
                hub_key: hub_key.clone(),
                relay: self.relay.clone(),
                direct: self.direct.clone(),
                device_id: device_id.clone(),
            }),
            _ => Remote::ByToken { name: self.name.clone(), id: self.id() },
        }
    }

    /// What it says under its name in the switcher: the first address a hub paired with a token had, or nothing.
    pub(crate) fn note(&self) -> Option<&str> {
        self.hosts.first().map(String::as_str)
    }

    /// Where a build before this one kept the token of a hub it paired with, if this was one.
    fn token_credential(&self, data: &std::path::Path) -> Option<String> {
        self.hub_key.is_none().then(|| self.device.as_ref().map(|device| credential_key(data, device))).flatten()
    }
}

/// The data directory scopes credentials, so a development checkout cannot use the installed app's key.
fn scope(data: &std::path::Path) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, data.to_string_lossy().as_bytes());
    let mut scope = String::with_capacity(64);
    for byte in digest.as_ref() {
        let _ = write!(scope, "{byte:02x}");
    }
    scope
}

/// Where a build before this one kept a paired hub's token, which this one lets go of.
fn credential_key(data: &std::path::Path, device: &DeviceId) -> String {
    format!("roundhouse/{}/{device}", scope(data))
}

/// Where the app keeps its own secret key, which it dials its own machine's hub with, and every hub it has paired with, so
/// it's one identity for every hub. Scoped by the data directory, so a development checkout never uses the installed
/// app's key.
pub(crate) fn client_key_credential(data: &std::path::Path) -> String {
    format!("roundhouse/{}/client-key", scope(data))
}

/// Keeps `hub` in the app's settings, in place of what it kept of the same hub, and of a hub paired with a token that has
/// its name, which pairing again replaces.
pub(crate) fn keep(hub: &PairedHub, cx: &mut AsyncApp) {
    let saved = SavedHub::of(hub);
    cx.update(|cx| {
        crate::settings::change(cx, |settings| {
            settings.hubs.retain(|old| old.id() != saved.id() && !(old.hub_key.is_none() && old.name == saved.name));
            settings.hubs.push(saved);
        });
    });
}

/// Selects `saved`: dials it, if it was paired by key, or shows its Pair again prompt, if it was paired with a token,
/// which lets go of the token the build before kept in the credential store.
pub(crate) fn open(saved: &SavedHub, view: &gpui_kit::WeakEntity<AppView>, window: &mut Window, cx: &mut App) {
    let intent = hubs::begin_selection(cx);
    let data = view.upgrade().map(|view| view.read(cx).hub.paths.data_dir.clone());
    if let Some(credential) = data.and_then(|data| saved.token_credential(&data)) {
        cx.delete_credentials(&credential).detach();
    }
    hubs::finish_selection(intent, saved.remote(), window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the build before kept, as its settings file holds it.
    const KEPT_BY_THE_BUILD_BEFORE: &str = r#"{"name":"Studio","hosts":["studio.local:7867"],"fingerprint":"q3B0ZWxsZXJzLWZpbmdlcnByaW50LXNoYTI1Ni1oYXN","device":"d1"}"#;

    /// A hub the build before paired with a token isn't dialed: the app can tell from what it saved, and asks to pair again.
    #[test]
    fn a_hub_paired_with_a_token_is_told_from_what_was_saved_and_asks_to_pair_again() {
        let saved: SavedHub = serde_json::from_str(KEPT_BY_THE_BUILD_BEFORE).unwrap();

        assert_eq!(saved.remote(), Remote::ByToken { name: "Studio".into(), id: saved.id() });
        assert_eq!(saved.id(), "q3B0ZWxsZXJzLWZpbmdlcnByaW50LXNoYTI1Ni1oYXN");
        assert_eq!(saved.note(), Some("studio.local:7867"));
        assert!(saved.token_credential(std::path::Path::new("/data")).is_some(), "its token is let go of");
    }

    /// A hub paired by key keeps nothing secret, and is dialed by what's kept.
    #[test]
    fn a_hub_paired_by_key_keeps_its_key_and_relay_and_no_secret() {
        let hub = PairedHub {
            hub_name: "Studio".into(),
            hub_key: "ab".repeat(32),
            relay: Some("https://relay.example/".into()),
            direct: Vec::new(),
            device_id: "me".into(),
        };

        let saved = SavedHub::of(&hub);

        assert_eq!(saved.remote(), Remote::ByKey(hub.clone()));
        assert_eq!(saved.id(), hub.hub_key);
        assert!(saved.token_credential(std::path::Path::new("/data")).is_none());
        let json = serde_json::to_string(&saved).unwrap();
        assert!(!json.contains("fingerprint") && !json.contains("hosts"), "{json}");
    }
}
