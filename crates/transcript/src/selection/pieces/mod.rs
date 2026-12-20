//! The kit turns a point into a place and paints what's selected for a leaf of Markdown, and does neither for a text it
//! didn't lay out, so this follows what it does for plain text laid out in pieces.

#[cfg(test)]
mod tests;

mod geometry;
pub(crate) use geometry::Pieces;
#[cfg(test)]
use geometry::{Span, boxes, highlight};
