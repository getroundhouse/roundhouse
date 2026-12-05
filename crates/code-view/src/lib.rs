//! Lines of code, drawn by one viewer that every place showing them hosts, as `docs/principles/layers.md` says. A
//! host gives it the text and how to colour it, and it numbers, colours, selects, copies, scrolls and finds, on
//! gpui-kit's editor.
#![warn(clippy::wildcard_enum_match_arm)]

mod colouring;
mod finding;
mod in_place;
mod lines;
mod numbers;
mod style;
#[cfg(test)]
mod testing;
mod view;

pub use lines::{COLOURED_UP_TO, Colours, Lines};
pub use view::CodeView;
