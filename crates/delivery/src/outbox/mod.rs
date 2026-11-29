//! The sending end: what it has sent that isn't finished with.

mod keeping;
pub use keeping::{Outbox, Until, Withdrawn};

#[cfg(test)]
mod tests;
