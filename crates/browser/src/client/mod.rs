//! Chrome's debugging protocol, over the pipe the browser was started with.

mod connection;
mod messages;
#[cfg(test)]
mod tests;

pub use connection::{Client, CommandError, Events};
pub use messages::{Event, SessionId};
