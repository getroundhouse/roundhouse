//! Windows and Linux, whose system tray the app puts no item in yet, so Settings doesn't offer keeping it running
//! there, and closing the window and quitting quit, as `docs/spec/settings.md` says.

use super::super::entries::{Entry, Heard};

/// Whether the app has an item in the system's menu bar here.
pub(crate) const SHOWS: bool = false;

/// No item can be made here.
pub(in super::super) enum Item {}

impl Item {
    /// `None`, since there's no item here.
    pub(in super::super) fn add(_heard: flume::Sender<Heard>) -> Option<Self> {
        None
    }

    pub(in super::super) fn show(&self, _entries: &[Entry]) {
        match *self {}
    }
}

/// Nothing, since without an item the app never leaves for the menu bar.
pub(in super::super) fn leave_the_dock() {}

/// Nothing, since without an item the app never leaves for the menu bar.
pub(in super::super) fn join_the_dock() {}
