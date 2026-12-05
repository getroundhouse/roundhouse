//! Draws a view into a picture with no screen, in an app themed as the real one is, so a picture comes out the same
//! each time it's drawn on one machine, as the gallery's have to, which are checked against the spec's.

#![warn(clippy::wildcard_enum_match_arm)]

mod app;
mod drawing;
mod error;
mod picture;

pub use app::app;
pub use drawing::{Pointer, draw, draw_and_measure, draw_at, draw_pointing};
pub use error::Error;
pub use picture::Picture;
