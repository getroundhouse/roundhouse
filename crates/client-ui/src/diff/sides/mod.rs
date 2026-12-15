//! Given the file as it was in the diff's commit, each side is whole, since what git leaves out between its hunks is
//! the same on both.

#[cfg(test)]
use std::ops::Range;

#[cfg(test)]
use protocol::model::PageLine;

#[cfg(test)]
use crate::patch::FilePatch;

#[cfg(test)]
mod tests;

mod coloured;
mod lines;
pub(super) use coloured::Line;
pub use lines::Versions;
pub(super) use lines::{Extent, Run, Side, Sides};
