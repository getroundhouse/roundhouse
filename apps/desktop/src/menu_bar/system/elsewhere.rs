//! Linux, whose system tray the app puts no item in yet, so Settings doesn't offer keeping it running there, and
//! closing the window and quitting quit, as `docs/spec/settings.md` says.

use std::path::Path;

use gpui_kit::App;

use super::super::entries::{Entry, Heard, Reading};

/// Whether the app has an item in the system's menu bar here.
pub(crate) const SHOWS: bool = false;

/// The setting's name, and what it says it does, which Settings doesn't offer here.
pub(crate) const SETTING: &str = "Keep running in the system tray";
pub(crate) const SETTING_DOES: &str = "Closing the window or quitting leaves Roundhouse in the system tray, showing this computer's hub. Quit from there to quit.";

/// No item can be made here.
pub(in super::super) enum Item {}

impl Item {
    /// `None`, since there's no item here.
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
