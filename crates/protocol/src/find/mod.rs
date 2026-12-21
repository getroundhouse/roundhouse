//! Literal text matching for Find in the open chat. The transcript supplies the searchable parts.
//! Global search uses the separate query language in [`transcript`].

mod search;
#[cfg(test)]
mod tests;

pub use search::{Needle, NeedleError};

pub mod transcript;
