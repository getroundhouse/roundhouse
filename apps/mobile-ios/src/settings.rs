//! What the person chooses in the phone's Settings, which belongs to the phone rather than the hub, as
//! `docs/principles/state.md` says: whether dictation is on, and the language it hears. It's saved as it changes, on
//! the saver's thread, and what can't be read or saved is logged.

use std::path::Path;

use client_core::this_device::{Choice, NotKept, Saver, read_json, write_json};
use gpui_kit::{App, BorrowAppContext as _, Context, Global, Subscription};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const FILE: &str = "settings.json";

/// What the person chose.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Chosen {
    pub(crate) dictation: Choice,
    pub(crate) dictation_language: dictation::Language,
    /// What a newer build saved that this one doesn't know, kept so that saving here doesn't lose it.
    #[serde(flatten)]
    others: Map<String, Value>,
}

/// What the person chose, and what saves it as it changes, for the app to hold.
pub struct Settings {
    chosen: Chosen,
    saver: Option<Saver<Chosen>>,
}

impl Global for Settings {}

impl Settings {
    /// Keeps them in `data_dir`, going on from what's saved there. What can't be read counts as nothing chosen, and
    /// goes to `failed`, as what can't be saved does, on the saver's thread.
    pub fn in_dir(data_dir: &Path, failed: impl Fn(NotKept) + Send + 'static) -> Self {
        let path = data_dir.join(FILE);
        let chosen = read_json(&path).unwrap_or_else(|e| {
            failed(e);
            None
        });
        let saver = Saver::start(move |chosen| write_json(&path, chosen), failed);
        Self { chosen: chosen.unwrap_or_default(), saver: Some(saver) }
    }

    /// Keeps them only until the app quits, such as for a picture of the app.
    pub fn in_memory() -> Self {
        Self { chosen: Chosen::default(), saver: None }
    }

    /// Hears once every change so far is saved, for an app to wait for as it quits.
    pub fn saved(&self) -> flume::Receiver<()> {
        match &self.saver {
            Some(saver) => saver.saved(),
            // The sender has gone, so there's nothing to wait for.
            None => flume::bounded(0).1,
        }
    }
}

/// Has the app hold `settings`, once, as it starts.
pub(crate) fn hold(settings: Settings, cx: &mut App) {
    cx.set_global(settings);
}

/// What the person chose.
pub(crate) fn get(cx: &App) -> &Chosen {
    &cx.global::<Settings>().chosen
}

/// Changes what the person chose, as `change` does, and saves it if that changed anything.
pub(crate) fn change(cx: &mut App, change: impl FnOnce(&mut Chosen)) {
    cx.update_global::<Settings, _>(|settings, _| {
        let was = settings.chosen.clone();
        change(&mut settings.chosen);
        if settings.chosen != was
            && let Some(saver) = &settings.saver
        {
            saver.save(settings.chosen.clone());
        }
    });
}

/// Has `changed` hear whenever what the person chose may have changed.
pub(crate) fn observe(cx: &mut App, changed: impl FnMut(&mut App) + 'static) -> Subscription {
    cx.observe_global::<Settings>(changed)
}

/// Has a view drawn again whenever what the person chose may have changed.
pub(crate) fn redraw<V: 'static>(cx: &mut Context<V>) -> Subscription {
    cx.observe_global::<Settings>(|_, cx| cx.notify())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_newer_build_saved_is_kept_and_what_this_one_chose_is_read() {
        let saved = r#"{"dictation":"on","dictation_language":"de","speech":"off"}"#;
        let chosen: Chosen = serde_json::from_str(saved).unwrap();
        assert_eq!(chosen.dictation, Choice::On);
        assert_eq!(chosen.dictation_language, dictation::Language::from_code("de").unwrap());
        let again: Value = serde_json::to_value(&chosen).unwrap();
        assert_eq!(again["speech"], "off", "kept for the build that knows it");
    }

    #[test]
    fn nothing_saved_asks_first_and_hears_any_language() {
        let chosen: Chosen = serde_json::from_str("{}").unwrap();
        assert_eq!(chosen.dictation, Choice::AskFirst);
        assert_eq!(chosen.dictation_language, dictation::Language::Auto);
    }
}
