//! Draws a view into a picture with no screen, in an app themed as the real one is, so a picture comes out the same
//! each time it's drawn on one machine. The gallery's are checked against the spec's, and a design's board is drawn by
//! it.

#![warn(clippy::wildcard_enum_match_arm)]

// GPUI's macros write their paths from `::gpui`, which is the kit until #3562.
extern crate gpui_kit as gpui;

mod app;
mod drawing;
mod error;
mod picture;

pub use app::app;
pub use drawing::{Pointer, draw, draw_and_measure, draw_at, draw_pointing, measure};
pub use error::Error;
pub use picture::Picture;
