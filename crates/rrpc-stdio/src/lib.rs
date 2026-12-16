#![warn(clippy::wildcard_enum_match_arm)]

mod bridge;
mod packet;
mod transport;

pub use transport::{Side, Stdio, negotiate};
