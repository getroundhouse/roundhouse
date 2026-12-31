use super::changes::CHANGES;
use super::connection_screens::CONNECTIONS;
use super::outline_screens::OUTLINE;
use super::photo_screens::PHOTOS;
use super::question_screens::QUESTIONS;
use super::screens::{Device, ON_AN_IPAD, SCREENS, Screen};
use super::voice_screens::VOICE;

pub(crate) fn screens() -> impl Iterator<Item = (&'static Screen, Device)> {
    SCREENS
        .iter()
        .chain(CONNECTIONS)
        .chain(OUTLINE)
        .chain(PHOTOS)
        .chain(QUESTIONS)
        .chain(CHANGES)
        .chain(VOICE)
        .chain(super::drawer::DRAWER)
        .map(|s| (s, Device::Phone))
        .chain(ON_AN_IPAD.iter().map(|s| (s, Device::IpadOnItsSide)))
}
