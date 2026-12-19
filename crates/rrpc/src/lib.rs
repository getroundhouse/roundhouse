#![doc = include_str!("../README.md")]
#![warn(clippy::wildcard_enum_match_arm)]

pub use rrpc_core::*;
pub use rrpc_macros::{message, protocol, service};

extern crate self as rrpc;
#[cfg(test)]
mod tests;
