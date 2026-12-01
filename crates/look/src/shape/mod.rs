//! Corners, edges and rules, in pixels rather than rems, so a corner stays as round whatever size text is set at.

#[cfg(test)]
mod tests;

mod corners;
pub use corners::{Corner, EDGE, QUOTE_RULE, Shaped, TAB_LINE};
