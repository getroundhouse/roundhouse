//! Finding itself, from the bar to what's counted, is in `crate::transcript::find`.

mod look;
pub(crate) mod markdown;
mod marked;
mod pattern;

pub(crate) use look::{FindLook, Marks, Part, Spot, TextId, behind, view_id};
pub(crate) use marked::{marked, marked_with_layout, styled};
pub(crate) use pattern::Pattern;
