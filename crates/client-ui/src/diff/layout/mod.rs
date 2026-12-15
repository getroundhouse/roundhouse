//! A line with a comment always shows, so a comment is never folded away, and one whose line isn't there now goes at
//! the end.

#[cfg(test)]
use protocol::model::{CommentId, DiffSide};

#[cfg(test)]
use super::opened::Opened;
#[cfg(test)]
use crate::patch::FilePatch;

#[cfg(test)]
mod tests;

mod shape;
pub use shape::{Band, Fold, Note, Row, STEP};
pub(super) use shape::{Old, Shape, rows};
