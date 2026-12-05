use super::{components, screens, voice_screens};

/// Every screen and sheet the gallery draws, by its name, with where the spec has it.
pub(crate) fn every_screen() -> impl Iterator<Item = (&'static str, &'static str)> {
    let screens = screens::SCREENS.iter().chain(voice_screens::VOICE).chain(screens::ON_AN_IPAD);
    let sheets = components::SHEETS.iter().map(|sheet| (sheet.name, sheet.spec));
    screens.map(|screen| (screen.name, screen.spec)).chain(sheets)
}
