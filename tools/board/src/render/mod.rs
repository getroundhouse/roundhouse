//! Draws a board into a picture at two pixels to a point, as the app draws it on a Mac.

mod drawing;
mod error;
mod icons;
mod laid;
mod screens;
mod text_system;

pub use drawing::{Rendered, inspect, render, render_in_pieces};
pub use error::RenderError;
