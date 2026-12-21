//! The diff's rows as the lines a code viewer shows: one column's, or each side's beside the other's, with their
//! numbers, tints and the rows between them that the diff draws, its folds, comments and the comment being written.

mod column;
mod fed;
#[cfg(test)]
mod tests;

pub use column::{Before, CommentAt, CommentLine};
pub use fed::{Fed, Format, key_of};
pub(super) use fed::{feed, highest};
