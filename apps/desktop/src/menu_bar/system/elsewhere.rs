//! Linux's system tray gets no item yet, so Settings doesn't offer keeping the app running there, as
//! `docs/spec/settings.md` says.

use std::path::Path;

use gpui_kit::App;

use super::super::entries::{Entry, Heard, Reading};

pub(crate) const SHOWS: bool = false;

/// Settings doesn't offer it here.
pub(crate) const SETTING: &str = "Keep running in the system tray";
pub(crate) const SETTING_DOES: &str = "Closing the window or quitting leaves Roundhouse in the system tray, showing this computer's hub. Quit from there to quit.";

pub(in super::super) enum Item {}

impl Item {
    pub(in super::super) fn add(_heard: flume::Sender<Heard>, _data_dir: &Path) -> Option<Self> {
        None
    }

    pub(in super::super) fn show(&self, _entries: &[Entry], _reading: Reading) {
        match *self {}
    }
}

/// `false`, since with no item, no copy of the app keeps running to be brought back.
pub(crate) fn bring_back_running(_data_dir: &Path) -> bool {
    false
}

/// Nothing to hide or show, since without an item the app never leaves for the menu bar.
pub(in super::super) struct Hiding;

impl Hiding {
    pub(in super::super) fn of(_cx: &mut App) -> Self {
        Self
    }

    #[expect(clippy::unused_self, reason = "it takes the place of the Mac's and Windows', which hide the window")]
    pub(in super::super) fn leave(&self, _cx: &App) {}

    #[expect(clippy::unused_self, reason = "it takes the place of the Mac's and Windows', which show the window")]
    pub(in super::super) fn come_back(&self, _cx: &App) {}
}
