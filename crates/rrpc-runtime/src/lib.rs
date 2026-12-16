#![warn(clippy::wildcard_enum_match_arm)]

mod client;
mod frame;
mod limits;
mod order;
mod processing;
mod server;
mod session;

pub use frame::{Pipe, Transport};
pub use limits::Limits;
pub use server::Server;
pub use session::Session;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod sequencing;

mod outbox;
pub use outbox::{Outbox, Timeline};

#[cfg(test)]
mod replay_tests;

mod setup;
pub use setup::{Optional, register};
