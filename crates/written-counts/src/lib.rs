//! A count of things as a person reads it. It has none of the workspace's other crates, so both `client-core` and
//! `look` write a count the same.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(test)]
mod tests;

mod shortened;
mod unsigned;
mod whole;

pub use shortened::shortened;
pub use unsigned::Unsigned;
pub use whole::whole;
