mod catching_up;
mod chat;
// Only a Mac hears, of the machines the tests run on, so only there can a recording start.
#[cfg(target_os = "macos")]
mod dictating;
mod dictation;
mod flows;
#[cfg(target_os = "macos")]
mod gallery;
mod reopening;
#[cfg(target_os = "macos")]
mod screen_places;
mod steps;
mod support;
