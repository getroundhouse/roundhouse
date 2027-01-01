//! The transcript holds what's selected of its texts rather than the window, since the kit's selection lets go once a
//! text holding either end of it isn't painted, which in a list that draws only what's in sight is as soon as that
//! text's row leaves the window.
//!
//! Each end names its text by what it's known by, which stays the same as it moves, so an end stays in it. A copy reads
//! the texts between the ends as they were parsed, drawn now or not, since the texts from one end to the other are
//! kept.

mod frames;
mod geometry;
mod keys;
mod menu;
mod paging;
mod pieces;
mod places;
mod pointer;
#[cfg(test)]
mod test_layouts;
#[cfg(test)]
mod tests;

pub(crate) use frames::{Scrolled, Scroller, drawn_last_frame};
pub(crate) use geometry::Geometry;
pub use keys::Way;
pub(crate) use paging::{Asked, Paging};
pub(crate) use pieces::Pieces;

mod selecting;
pub use selecting::KEY_CONTEXT;
pub(crate) use selecting::Selection;
use selecting::{Drag, Drawn, End, Selecting, Spot, Unit};
