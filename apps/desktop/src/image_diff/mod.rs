//! The hub reads the image before from the base commit and the image after from the selected commit or worktree.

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
