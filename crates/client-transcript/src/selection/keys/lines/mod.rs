//! As a drag goes by what shows, so does a move, but for the end's own text, any line of which is one to go to, since
//! an area scrolls to it. A run keeps to where across its first move started, so a run past a shorter line comes back
//! to it after.
//!
//! GPUI draws the place where a row wraps at the end of the row before, so a run keeps which of the two rows the end is
//! on.

mod nearest;
#[cfg(test)]
mod tests;

pub(super) use nearest::Run;
#[cfg(test)]
use nearest::{Line, move_a_line};
