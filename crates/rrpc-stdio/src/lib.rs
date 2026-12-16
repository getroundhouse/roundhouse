#![warn(clippy::wildcard_enum_match_arm)]

mod bridge;
mod packet;
mod preface;
mod transport;

pub use rrpc_core::Side;
pub use transport::{Stdio, negotiate, negotiate_profile};
