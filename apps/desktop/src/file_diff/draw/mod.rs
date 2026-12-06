//! What the diff draws in its lines' viewer: the rows between lines, its folds, comments and the comment being
//! written, and the button in a line's gutter that adds a comment to it.

mod between;
mod control;

pub(super) use between::{between, gutter};
pub(super) use control::add_button;

#[cfg(test)]
mod tests;
