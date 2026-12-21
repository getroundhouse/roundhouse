//! Client features declare their signals beside the code that emits them.
//! The client uses these for export. The hub uses them for discovery only.
#![warn(clippy::wildcard_enum_match_arm)]

mod registry;
#[cfg(test)]
mod tests;

pub use registry::SIGNALS;
