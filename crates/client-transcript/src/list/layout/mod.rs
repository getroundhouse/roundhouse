//! A row's place comes from the rows laid out around one row, so the rows nobody is looking at are never measured for
//! it. One out of the window whose height is known is only given its place.

#[cfg(test)]
use gpui_kit::{Pixels, px};

#[cfg(test)]
use super::state::Place;

#[cfg(test)]
mod tests;

mod placement;
pub(super) use placement::{Anchor, Layout, Rows, Start, lay_out};
#[cfg(test)]
pub(super) use placement::{LaidRow, OVERDRAW};
