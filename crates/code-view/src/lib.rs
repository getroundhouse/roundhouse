//! Lines of code, drawn by one viewer that every place showing them hosts, as `docs/principles/layers.md` says. A
//! host gives it the text, how to colour it and what to show beside it, and it numbers, colours, selects, copies,
//! scrolls and finds, on gpui-kit's editor. A host that saves what's typed lets the person type in it.
#![warn(clippy::wildcard_enum_match_arm)]

// GPUI's macros write their paths from `::gpui`, which is the kit until #3562.
extern crate gpui_kit as gpui;

mod colouring;
mod feed;
mod finding;
mod in_place;
#[cfg(any(test, feature = "testing"))]
mod keys;
mod layered;
mod lines;
#[cfg(feature = "testing")]
pub mod on_boards;
mod style;
#[cfg(test)]
mod testing;
mod view;

pub use feed::{At, Between, Change, Feed, Gutter, Height, Numbers, Rows, Tint};
#[cfg(any(test, feature = "testing"))]
pub use keys::{TO_THE_FIRST_LINE, TO_THE_LAST_LINE};
pub use layered::{DrawRows, LineControl, RowSpace};
pub use lines::{COLOURED_UP_TO, Colours, Lines};
pub use view::{CodeView, CodeViewEvent, LongLines, Replacement};
