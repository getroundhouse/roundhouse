//! Lines of code, drawn by one viewer that every place showing them hosts, as `docs/principles/layers.md` says. A
//! host gives it the text, how to colour it and what to show beside it, and it numbers, colours, selects, copies,
//! scrolls and finds, on gpui-kit's editor.
#![warn(clippy::wildcard_enum_match_arm)]

mod colouring;
mod feed;
mod finding;
mod in_place;
mod layered;
mod lines;
mod style;
#[cfg(test)]
mod testing;
mod view;

pub use feed::{At, Between, Change, Feed, Gutter, Height, Numbers, Rows, Tint};
pub use layered::{DrawRows, LineControl};
pub use lines::{COLOURED_UP_TO, Colours, Lines};
pub use view::CodeView;
