//! Nothing else in the hub knows `gh`'s flags or what it prints.

mod reading;
mod running;
#[cfg(test)]
#[cfg(unix)]
mod tests;
mod token;

pub(crate) use reading::GhProgram;
pub use reading::{Gh, GhRead, GhTokens, GhUnread};
