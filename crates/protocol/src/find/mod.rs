//! The hub and every client match a [`Needle`] the same way: the hub to say which of a chat's events hold it, and a
//! client to say where it is in what the chat shows.
//!
//! The hub doesn't render Markdown, so it looks past [`MARKS`] and how much whitespace there is, and finds `parser is`
//! in `**parser** is` or across a line. A phrase across a link, which renders as only its words, isn't found.

#[cfg(test)]
use std::ops::Range;

#[cfg(test)]
use serde_json::Value;

#[cfg(test)]
use crate::event::{ContentBlock, EventBody};

mod loose;
#[cfg(test)]
mod tests;

mod search;
pub use search::{Found, MARKS, Needle, NeedleError};

pub mod transcript;
