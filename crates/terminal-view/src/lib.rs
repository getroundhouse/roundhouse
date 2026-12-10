//! The copy of what a terminal shows is client-core's, and this view only draws it and passes input on, as
//! `docs/principles/layers.md` says of every view.
#![warn(clippy::wildcard_enum_match_arm)]

// GPUI's macros write their paths from `::gpui`, which is the kit until #3562.
extern crate gpui_kit as gpui;

mod color;
mod fitting;
mod grid;
mod keys;
mod view;

pub use fitting::Room;
pub use view::{KEY_CONTEXT, SHOWN_ID, TerminalView, bind_keys};
