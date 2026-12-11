//! Draws a board into a picture at two pixels to a point, as the app draws it on a Mac.

mod changed;
mod drawing;
mod error;
mod icons;
mod laid;
mod looking;
mod outlined;
mod placed;
mod screens;
mod sheet;
mod text_system;
mod warnings;

pub use changed::{Changed, changed};
pub(crate) use drawing::drawn_ago;
pub use drawing::{Rendered, outlined, render, render_in_pieces};
pub use error::RenderError;
pub use looking::{Framed, READ_WHOLE, compare, frames, look, overview};
pub use warnings::Warning;
