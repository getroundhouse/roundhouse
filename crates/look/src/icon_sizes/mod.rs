//! Each is in pixels, as a corner and a space are, so an icon stays as it is whatever size text is set at.

#[cfg(test)]
mod tests;

mod sizing;
pub use sizing::{IconSize, IconSizing};
