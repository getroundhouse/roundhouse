//! What a terminal shows, kept by the worker from what the program in it writes. A client holds no copy of its own,
//! and shows the rows it's sent. It does no IO and has no UI.
#![warn(clippy::wildcard_enum_match_arm)]

mod mirror;

pub use mirror::{Mirror, MirrorError, QUIET_BEFORE_COMPRESSING, Tracked};
