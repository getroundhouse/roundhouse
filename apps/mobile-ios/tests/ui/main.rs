// GPUI's macros write their paths from `::gpui`, which is the kit until #3562.
extern crate gpui_kit as gpui;

mod agent_selection;
mod attachments;
mod catching_up;
mod changes;
mod chat;
// Only on a Mac, where they were written. Windows and Linux hear too, but these haven't been run there.
#[cfg(target_os = "macos")]
mod dictating;
mod dictation;
mod drawer;
mod flows;
mod follows;
#[cfg(target_os = "macos")]
mod gallery;
mod goals;
mod in_use;
mod performance;
mod proposals;
#[cfg(target_os = "macos")]
mod recordings;
mod reopening;
mod steps;
mod support;
