//! With Shift, an arrow moves the end of what's selected that moved last, by a drag, a Shift-click or a key, and the
//! other end stays, as in any text.

mod lines;
mod moving;
mod sight;
#[cfg(test)]
mod tests;

pub(in crate::selection) use moving::Keyed;
pub use moving::Way;
#[cfg(test)]
use moving::word_beside;
use moving::{Step, Tried, character_beside};
