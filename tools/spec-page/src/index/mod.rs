//! What the page shows, read from the spec. It's written beside the page as JSON, so another viewer can be drawn
//! from it too.

#[cfg(test)]
mod tests;

mod document;
#[cfg(test)]
use document::listed;
pub(crate) use document::{
    Area, Block, Confirmation, Index, NOT_BUILT, Place, Screen, Section, Table, UNCONFIRMED, read,
};
#[cfg(test)]
pub(crate) use document::{Size, area};
