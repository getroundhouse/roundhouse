//! Where dictation can't reach other apps, since only a Mac's is built: no key is heard outside the app, so nothing is
//! dictated into another app's field.

use crate::elsewhere::held::Key;
use crate::elsewhere::inserting::{Insertion, NotInserted, PutBack};
use crate::elsewhere::other_apps::Target;
use crate::elsewhere::placing::Display;

/// Nothing here hears keys pressed in other apps.
pub(crate) fn watch() -> Option<flume::Receiver<Key>> {
    None
}

/// Nothing here reads the app in front.
pub(crate) fn target() -> Option<Target> {
    None
}

/// Nothing here floats over other apps, so no display is needed.
pub(crate) fn displays() -> Vec<Display> {
    Vec::new()
}

/// No strip floats here, since no display is given for it, so no window needs to float apart from the app.
pub(crate) fn float_apart(_: &gpui_kit::Window) {}

pub(crate) fn insert(_: &str) -> Insertion {
    Err(NotInserted::NotHere)
}

/// Nothing is ever pasted here, so there's nothing to put back.
pub(crate) fn put_back(_: PutBack) {}
