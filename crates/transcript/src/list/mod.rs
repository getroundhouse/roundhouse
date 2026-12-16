//! The transcript's own list rather than GPUI's, so a long session costs no more to show than a short one.
//! `docs/decisions/transcript-has-its-own-list.md` has the rules it's built to.

mod element;
mod heights;
mod layout;
mod state;

#[cfg(doc)]
use heights::Heights;
#[cfg(doc)]
use layout::Anchor;
pub use state::Place;
pub(crate) use state::Reading;

mod transcript_list;

pub use transcript_list::TranscriptList;
pub(crate) use transcript_list::{EDGE, Rows};
