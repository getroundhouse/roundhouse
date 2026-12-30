//! One file's diff against a worktree's base, read a page at a time, as [`protocol::model::FileDiff`] says.

mod diffing;
mod finding;
mod pages;
#[cfg(test)]
mod tests;

pub(super) use diffing::compare;
pub(crate) use diffing::diff_file;
