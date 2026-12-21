#[cfg(test)]
use std::ops::Range;

#[cfg(test)]
use super::layout::{Anchor, Start};

mod heading;
mod scrollbar;
mod still;

#[cfg(test)]
mod tests;

mod keeping;
mod moving;
use keeping::Keeping;
pub use keeping::Place;
pub(crate) use keeping::Reading;
pub(super) use keeping::State;
