//! The app against a real hub with the fake agent, in a phone-sized window on the Mac. A test here taps what
//! someone would tap, and checks what the app shows and what the hub then holds.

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
mod steps;
mod support;
