//! The hub reads each side: the one before from the commit the diff was taken from, and the one after from the
//! worktree.

mod difference;
mod drawing;
mod pictures;
mod stacked;

#[cfg(test)]
mod tests;

mod comparison;
#[cfg(test)]
use comparison::side;
pub use comparison::{Comparison, ImageDiff, KEY_CONTEXT, Shown, comparison};
use comparison::{Outcome, Side};
pub(crate) use pictures::{has_lines_too, has_pictures, shows_pictures};
