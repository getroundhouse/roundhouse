//! The transcript keeps these texts' selection, rather than the window, so what's selected and found outlasts their
//! rows being drawn. `docs/decisions/transcript-keeps-its-texts.md` has why.

pub(crate) use at::{Among, Of, Place, TextAt};
pub(crate) use fences::ClosedFence;
pub(crate) use marked::Marked;
use parse::Taken;
pub(crate) use parse::{ATOM, Leaf, Parsed, TableCell, TopBlock, leaves, top_blocks, top_blocks_and_items};
pub(crate) use plain::{Plain, PlainText};
pub(crate) use style::Style;

mod at;
mod beside;
mod budget;
mod code_blocks;
mod dimming;
mod draws;
mod element;
mod fences;
mod marked;
mod moves;
mod parse;
mod parsing;
mod plain;
mod style;
mod written;

#[cfg(test)]
mod tests;

mod cache;
use cache::{AT_ONCE, Store, Text};
pub(crate) use cache::{Leaves, TextKey, Texts};
pub(crate) use draws::{Draws, Extensions};
pub(crate) use written::Written;
