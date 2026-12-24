use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use client_core::this_device::{Choice, NotKept, Saver, read_json, write_json};
use client_core::workspace_order::Sort;
use gpui_kit::{App, BorrowAppContext as _, Context, Global, Subscription};
use protocol::model::{ProjectId, SectionId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sound::Quieting;
use update_feed::Channel;

use crate::saving::saved_before_quitting;
use crate::sidebar::Layout;
use crate::sounds::Sound;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a switch in Settings, independent of the others, and saved as true or false"
)]
pub(crate) struct Settings {
    /// The hubs the app has paired with, leaving out any whose saved form it can't read, such as one saved with a
    /// token.
    #[serde(default, deserialize_with = "crate::app::saved_hubs::readable")]
    pub(crate) hubs: Vec<client_dial::PairedHub>,
    #[serde(default)]
    pub(crate) selected_hub: Option<protocol::model::HubKey>,
    #[serde(default, deserialize_with = "read_channel")]
    pub(crate) update_channel: Channel,
    /// Thinking shows in full, rather than as a line to open.
    #[serde(default)]
    pub(crate) always_expand_thinking: bool,
    #[serde(default)]
    pub(crate) sidebar_layout: Layout,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sidebar_filter: Option<ProjectId>,
    #[serde(default)]
    pub(crate) collapsed_sections: BTreeSet<SectionId>,
    #[serde(default)]
    pub(crate) sidebar_sort: Sort,
    /// Nothing takes out a project that's no longer listed, since it may be another hub's.
    #[serde(default)]
    pub(crate) collapsed_projects: BTreeSet<ProjectId>,
    /// For a project this doesn't name, and until one is dragged, the hub's order holds.
    #[serde(default)]
    pub(crate) project_order: Vec<ProjectId>,
    /// On unless turned off, since an agent finishing while you're elsewhere is what the app is for.
    #[serde(default = "on")]
    pub(crate) notify: bool,
    /// `None` until someone chooses, when it's on for a release and off for a build from a checkout, as
    /// `menu_bar::keeps_running` says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) keep_in_menu_bar: Option<bool>,
    #[serde(default = "on")]
    pub(crate) play_sound: bool,
    #[serde(default, deserialize_with = "Sound::or_chime")]
    pub(crate) sound: Sound,
    /// Asks first until the person chooses, since turning it on downloads a model of a gigabyte or so.
    #[serde(default)]
    pub(crate) dictation: Choice,
    /// A named input stays selected while disconnected. None follows the system at recording time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) dictation_microphone: Option<sound::MicrophoneChoice>,
    /// The language what's dictated is heard in. Auto unless chosen, since the model hears any of its languages under
    /// Auto, and a wrong one far worse.
    #[serde(default)]
    pub(crate) dictation_language: dictation::Language,
    /// Holding the right Command key in another app dictates into it. Off unless chosen, since it listens for a key in
    /// every app.
    #[serde(default)]
    pub(crate) dictate_elsewhere: bool,
    /// Off unless chosen, since it changes the whole system's sound rather than the app's.
    #[serde(default)]
    pub(crate) mute_while_dictating: bool,
    /// Pauses what the Now Playing app plays. Off unless chosen, since it pauses another app.
    #[serde(default)]
    pub(crate) pause_while_dictating: bool,
    /// Whether what's dictated is kept on this Mac, with its audio. Off unless chosen, since it's what someone said.
    #[serde(default)]
    pub(crate) keep_recordings: bool,
    /// Asks first until the person chooses, since turning it on downloads the voice.
    #[serde(default)]
    pub(crate) speech: Choice,
    #[serde(default, with = "crate::settings::speech_speed")]
    pub(crate) speech_speed: conversation::Speed,
    /// Settings this build doesn't know, which a newer one wrote, kept so that saving here doesn't lose them.
    #[serde(flatten)]
    pub(super) others: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hubs: Vec::new(),
            selected_hub: None,
            update_channel: Channel::default(),
            always_expand_thinking: false,
            sidebar_layout: Layout::default(),
            sidebar_filter: None,
            collapsed_sections: BTreeSet::new(),
            sidebar_sort: Sort::default(),
            collapsed_projects: BTreeSet::new(),
            project_order: Vec::new(),
            notify: on(),
            keep_in_menu_bar: None,
            play_sound: on(),
            sound: Sound::default(),
            dictation: Choice::default(),
            dictation_microphone: None,
            dictation_language: dictation::Language::default(),
            dictate_elsewhere: false,
            mute_while_dictating: false,
            pause_while_dictating: false,
            keep_recordings: false,
            speech: Choice::default(),
            speech_speed: conversation::Speed::default(),
            others: Map::new(),
        }
    }
}

impl Settings {
    pub(crate) fn quiets_while_dictating(&self, how: Quieting) -> bool {
        match how {
            Quieting::MuteOutput => self.mute_while_dictating,
            Quieting::PauseMedia => self.pause_while_dictating,
        }
    }

    pub(crate) fn set_quiets_while_dictating(&mut self, how: Quieting, on: bool) {
        match how {
            Quieting::MuteOutput => self.mute_while_dictating = on,
            Quieting::PauseMedia => self.pause_while_dictating = on,
        }
    }
}

// A channel introduced by a newer build mustn't make the app forget its paired hubs.
fn read_channel<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<Channel, D::Error> {
    let value = Value::deserialize(reader)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

fn on() -> bool {
    true
}

#[derive(Clone, Debug)]
pub(super) struct SettingsFile {
    pub(super) path: PathBuf,
}

impl SettingsFile {
    pub(super) fn in_dir(dir: &Path) -> Self {
        Self { path: dir.join(protocol::paths::DESKTOP_SETTINGS_FILE) }
    }

    /// What's saved, or every setting as nobody has chosen when nothing is, or what is can't be read.
    pub(super) fn read(&self) -> Settings {
        let read = read_json(&self.path).unwrap_or_else(|error| {
            tracing::warn!(
                name: "settings.unread",
                %error,
                "Couldn't read the settings, so they start as nobody has chosen"
            );
            None
        });
        read.unwrap_or_default()
    }

    pub(super) fn write(&self, settings: &Settings) -> Result<(), NotKept> {
        write_json(&self.path, settings)
    }
}

struct Current {
    pub(super) settings: Settings,
    pub(super) saver: Saver<Settings>,
}

impl Global for Current {}

/// Loads the settings once, before anything shows them. The app waits for them to be saved as it quits.
pub(crate) fn load(data_dir: &Path, cx: &mut App) {
    if cx.has_global::<Current>() {
        return;
    }
    let file = SettingsFile::in_dir(data_dir);
    let settings = file.read();
    let (failures, failed) = flume::unbounded();
    let saver = Saver::start(move |settings| file.write(settings), move |failure| drop(failures.send(failure)));
    cx.set_global(Current { settings, saver });
    cx.spawn(async move |cx| {
        while let Ok(failure) = failed.recv_async().await {
            let detail = format!("They're in force until the app quits. {failure}");
            cx.update(|cx| crate::asking::tell("Couldn't save settings", detail, cx));
        }
    })
    .detach();
    saved_before_quitting(|current: &Current| current.saver.saved(), cx);
}

/// Every setting is as nobody has chosen until they're loaded.
pub(crate) fn get(cx: &App) -> Settings {
    cx.try_global::<Current>().map_or_default(|current| current.settings.clone())
}

/// Saves them in the background. Whatever shows them draws again.
pub(crate) fn change(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let Some(current) = cx.try_global::<Current>() else { return };
    let mut settings = current.settings.clone();
    change(&mut settings);
    if settings == current.settings {
        return;
    }
    current.saver.save(settings.clone());
    cx.update_global::<Current, _>(|current, _| current.settings = settings);
}

/// Calls `changed` whenever the settings change, for what follows a setting outside any view.
pub(crate) fn observe_in_app(cx: &mut App, changed: impl FnMut(&mut App) + 'static) -> Subscription {
    cx.observe_global::<Current>(changed)
}

pub(crate) fn observe<V: 'static>(
    cx: &mut Context<V>,
    changed: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<Current>(changed)
}
