//! The hubs a phone has paired with, and the one it shows, which the vault keeps.

use client_dial::PairedHub;
use protocol::model::HubKey;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedHubs {
    /// In the order they were paired.
    hubs: Vec<PairedHub>,
    /// What [`PairedHubs::shown`] returns, as long as it names one of `hubs`.
    shown: Option<HubKey>,
}

impl PairedHubs {
    pub fn all(&self) -> &[PairedHub] {
        &self.hubs
    }

    /// The hub the phone shows, which is the first if the one chosen isn't kept, and `None` only with none kept.
    pub fn shown(&self) -> Option<&PairedHub> {
        self.shown.as_ref().and_then(|key| self.find(key)).or_else(|| self.hubs.first())
    }

    /// Keeps `hub`, in place of what was kept of it, since pairing with a hub again can change where it's found, and
    /// shows it.
    pub fn keep(&mut self, hub: PairedHub) {
        self.shown = Some(hub.hub_key.clone());
        match self.hubs.iter_mut().find(|kept| kept.hub_key == hub.hub_key) {
            Some(kept) => *kept = hub,
            None => self.hubs.push(hub),
        }
    }

    /// Shows the hub `key` names, if it's kept, and returns it.
    pub fn show(&mut self, key: &HubKey) -> Option<&PairedHub> {
        let index = self.hubs.iter().position(|hub| &hub.hub_key == key)?;
        self.shown = Some(key.clone());
        self.hubs.get(index)
    }

    /// Forgets the hub `key` names. If it was shown, the first left shows.
    pub fn forget(&mut self, key: &HubKey) {
        self.hubs.retain(|hub| &hub.hub_key != key);
        if self.shown.as_ref() == Some(key) {
            self.shown = None;
        }
    }

    fn find(&self, key: &HubKey) -> Option<&PairedHub> {
        self.hubs.iter().find(|hub| &hub.hub_key == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hub(name: &str, key: &str) -> PairedHub {
        PairedHub { hub_name: name.to_string(), hub_key: key.repeat(32).into(), relay: None, direct: Vec::new() }
    }

    fn names(hubs: &PairedHubs) -> Vec<&str> {
        hubs.all().iter().map(|hub| hub.hub_name.as_str()).collect()
    }

    fn shown(hubs: &PairedHubs) -> Option<&str> {
        hubs.shown().map(|hub| hub.hub_name.as_str())
    }

    #[test]
    fn a_hub_paired_with_is_added_and_shown_and_one_paired_with_again_is_renewed_in_place() {
        let mut hubs = PairedHubs::default();

        hubs.keep(hub("Den", "ab"));
        hubs.keep(hub("Studio", "cd"));
        hubs.keep(hub("Den, renamed", "ab"));

        assert_eq!(names(&hubs), ["Den, renamed", "Studio"]);
        assert_eq!(shown(&hubs), Some("Den, renamed"));
    }

    #[test]
    fn showing_a_hub_that_isnt_kept_leaves_the_one_shown() {
        let mut hubs = PairedHubs::default();
        hubs.keep(hub("Den", "ab"));
        hubs.keep(hub("Studio", "cd"));

        assert_eq!(hubs.show(&"ab".repeat(32).into()).map(|hub| hub.hub_name.as_str()), Some("Den"));
        assert_eq!(hubs.show(&"ef".repeat(32).into()), None);

        assert_eq!(shown(&hubs), Some("Den"));
    }

    #[test]
    fn forgetting_the_hub_shown_shows_the_first_left_and_forgetting_the_last_shows_none() {
        let mut hubs = PairedHubs::default();
        hubs.keep(hub("Den", "ab"));
        hubs.keep(hub("Studio", "cd"));
        hubs.keep(hub("Attic", "ef"));

        hubs.forget(&"cd".repeat(32).into());
        assert_eq!((names(&hubs), shown(&hubs)), (vec!["Den", "Attic"], Some("Attic")), "one not shown");
        hubs.forget(&"ef".repeat(32).into());
        assert_eq!((names(&hubs), shown(&hubs)), (vec!["Den"], Some("Den")), "the one shown");
        hubs.forget(&"ab".repeat(32).into());
        assert_eq!((names(&hubs), shown(&hubs)), (vec![], None), "the last");
    }

    #[test]
    fn what_was_kept_naming_a_hub_it_doesnt_list_shows_the_first() {
        let key = "ab".repeat(32);
        let kept = format!(r#"{{"hubs":[{{"hub_name":"Den","hub_key":"{key}"}}],"shown":"{}"}}"#, "cd".repeat(32));

        let hubs: PairedHubs = serde_json::from_str(&kept).unwrap();

        assert_eq!(shown(&hubs), Some("Den"));
    }
}
