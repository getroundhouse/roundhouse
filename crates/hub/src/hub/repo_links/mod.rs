//! Each project's link to its repository on GitHub is GitHub's ID for it, so a rename or a move to another owner
//! changes what's read and leaves the link.

mod finding;
mod linking;
pub(crate) use linking::Passes;
mod listing;
pub(crate) use listing::SeenLately;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::{linked_on_github, read_and_linked};
mod using;
