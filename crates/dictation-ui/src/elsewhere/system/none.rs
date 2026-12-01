use crate::elsewhere::held::Key;
use crate::elsewhere::inserting::{Insertion, NotInserted, PutBack};
use crate::elsewhere::other_apps::Target;
use crate::elsewhere::placing::Display;

pub(crate) fn watch() -> Option<flume::Receiver<Key>> {
    None
}

pub(crate) fn target() -> Option<Target> {
    None
}

pub(crate) fn displays() -> Vec<Display> {
    Vec::new()
}

pub(crate) fn float_apart(_: &gpui_kit::Window) {}

pub(crate) fn insert(_: &str) -> Insertion {
    Err(NotInserted::NotHere)
}

pub(crate) fn put_back(_: PutBack) {}
