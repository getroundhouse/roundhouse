#![warn(clippy::wildcard_enum_match_arm)]

mod stream;

pub use stream::{Iroh, PREFIX, serve_stream};
