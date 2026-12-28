//! The parts of a transcript item, in the order a person reads them.
#![warn(clippy::wildcard_enum_match_arm)]

pub mod calls;
mod line;
pub mod remote_command;

pub use line::{chunked, has_no_line, visible_call};

#[cfg(feature = "find")]
pub mod markdown;
#[cfg(feature = "find")]
pub mod output;
#[cfg(feature = "find")]
mod parts;
#[cfg(feature = "find")]
mod reading;
#[cfg(feature = "find")]
mod tools;

#[cfg(feature = "find")]
pub use parts::{Fold, Part};
#[cfg(feature = "find")]
pub use reading::{Count, count, exit_output, visit};

#[cfg(all(test, feature = "find"))]
mod tests;
