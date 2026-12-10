#![cfg(test)]

// GPUI's macros write their paths from `::gpui`, which is the kit until #3562.
extern crate gpui_kit as gpui;

// A board is drawn only on a Mac, so only there is there a layout or a picture to test.
#[cfg(target_os = "macos")]
mod handheld;
#[cfg(target_os = "macos")]
#[expect(clippy::too_many_lines, reason = "a board is one expression, with a line for each of its parts")]
mod laid_out;
#[cfg(target_os = "macos")]
mod layout;
#[cfg(target_os = "macos")]
mod looking;
#[cfg(target_os = "macos")]
mod screens;
#[cfg(target_os = "macos")]
mod windows;
