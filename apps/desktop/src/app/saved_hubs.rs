//! The hubs the app has paired with, kept in its settings. Nothing in one is secret: the app dials it with its own key.

use client_dial::PairedHub;
use gpui_kit::{App, AsyncApp, Window};
use serde::{Deserialize, Deserializer};
use std::fmt::Write as _;

use super::hubs;

/// The hubs saved in the settings. An entry that can't be read as a [`PairedHub`], such as one saved with a token, is
/// left out, so the person pairs again and no other setting is lost with it.
pub(crate) fn readable<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<PairedHub>, D::Error> {
    let saved = Vec::<serde_json::Value>::deserialize(deserializer)?;
    Ok(saved.into_iter().filter_map(|hub| serde_json::from_value(hub).ok()).collect())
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

/// Where the app keeps its own secret key, one identity for every hub. Scoped by the data directory.
pub(crate) fn client_key_credential(data: &std::path::Path) -> String {
    format!("roundhouse/{}/client-key", scope(data))
}

/// Keeps `hub` in the app's settings, replacing any earlier entry for the same hub.
pub(crate) fn keep(hub: &PairedHub, cx: &mut AsyncApp) {
    let hub = hub.clone();
    cx.update(|cx| {
        crate::settings::change(cx, |settings| saved_in(&mut settings.hubs, hub));
    });
}

/// A hub is the same hub as one saved when it has the same key, which a pairing link from another machine doesn't.
fn saved_in(hubs: &mut Vec<PairedHub>, hub: PairedHub) {
    hubs.retain(|old| old.hub_key != hub.hub_key);
    hubs.push(hub);
}

/// Selects `saved`.
pub(crate) fn open(saved: &PairedHub, window: &mut Window, cx: &mut App) {
    let intent = hubs::begin_selection(cx);
    hubs::finish_selection(intent, saved.clone(), window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Saved {
        #[serde(deserialize_with = "readable")]
        hubs: Vec<PairedHub>,
    }

    /// A hub saved with a token, as the settings file holds it.
    const KEPT_BY_THE_BUILD_BEFORE: &str = r#"{"name":"Studio","hosts":["studio.local:7867"],"fingerprint":"q3B0ZWxsZXJzLWZpbmdlcnByaW50LXNoYTI1Ni1oYXN","device":"d1"}"#;

    #[test]
    fn a_hub_saved_with_a_token_is_left_out_and_one_paired_by_key_is_kept() {
        let key = "ab".repeat(32);
        let kept = format!(r#"{{"hub_name":"Den","hub_key":"{key}","relay":"https://relay.example/"}}"#);
        let text = format!(r#"{{"hubs":[{KEPT_BY_THE_BUILD_BEFORE},{kept}]}}"#);

        let saved: Saved = serde_json::from_str(&text).unwrap();

        assert_eq!(saved.hubs.len(), 1, "{:?}", saved.hubs);
        assert_eq!(saved.hubs[0].hub_name, "Den");
        assert_eq!(saved.hubs[0].hub_key.as_str(), key);
    }

    #[test]
    fn a_hub_paired_by_key_is_saved_with_its_key_and_relay_and_no_secret() {
        let hub = PairedHub {
            hub_name: "Studio".into(),
            hub_key: "ab".repeat(32).into(),
            relay: Some("https://relay.example/".into()),
            direct: Vec::new(),
        };

        let json = serde_json::to_string(&hub).unwrap();

        assert_eq!(serde_json::from_str::<PairedHub>(&json).unwrap(), hub);
        assert!(!json.contains("fingerprint") && !json.contains("hosts") && !json.contains("token"), "{json}");
    }

    #[spec_link::spec("sidebar/hub-switcher.md", "once-paired-the-hub-is-saved-and-the-window-shows-it")]
    #[test]
    fn a_hub_with_another_key_is_saved_beside_the_first_and_one_with_the_same_key_in_its_place() {
        let relay = |name: &str| Some(format!("https://{name}.example/"));
        let studio = PairedHub {
            hub_name: "Studio".into(),
            hub_key: "ab".repeat(32).into(),
            relay: relay("one"),
            direct: Vec::new(),
        };
        let den = PairedHub { hub_name: "Den".into(), hub_key: "cd".repeat(32).into(), ..studio.clone() };
        let renewed = PairedHub { relay: relay("two"), ..studio.clone() };

        let mut hubs = Vec::new();
        for hub in [&studio, &den, &renewed] {
            saved_in(&mut hubs, hub.clone());
        }

        assert_eq!(hubs, [den, renewed]);
    }
}
