//! A line with a comment always shows, so a comment is never folded away, and one whose line isn't there now goes at
//! the end.

#[cfg(test)]
use super::opened::Opened;
#[cfg(test)]
use crate::patch::FilePatch;
#[cfg(test)]
use protocol::model::{CommentId, DiffSide};

#[cfg(test)]
mod tests;

mod shape;
pub(super) use shape::{Fold, Note, Old, Row, STEP, Shape, rows, same_row};
