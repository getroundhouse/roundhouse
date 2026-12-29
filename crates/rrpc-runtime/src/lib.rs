#![warn(clippy::wildcard_enum_match_arm)]

mod channel;
mod client;
mod compression;
mod connection;
mod drain;
mod frame;
mod limits;
mod order;
mod pipeline;
mod processing;
pub mod reconnect;
mod recovery;
#[cfg(test)]
mod redial_tests;
mod server;
mod session;

pub use channel::Channel;
pub use compression::Compression;
pub use connection::{Connection, ConnectionBuilder, Duplex};
pub use drain::ServerDrain;
pub use frame::{Pipe, Transport};
pub use limits::Limits;
pub use server::Server;
pub use session::Session;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod deferred_tests;

#[cfg(test)]
mod sequencing;

#[cfg(test)]
mod relay_tests;

#[cfg(test)]
mod wake_tests;

#[cfg(test)]
mod refusal_tests;

#[cfg(test)]
mod rest_tests;

mod outbox;
pub use outbox::Publishers;

#[cfg(test)]
mod replay_tests;

#[cfg(test)]
mod window_tests;

#[cfg(test)]
mod catch_up_tests;

mod setup;
pub use setup::{Optional, register};

#[cfg(test)]
mod ownership_tests;

#[cfg(test)]
mod shutdown_tests;

#[cfg(test)]
mod view_tests;
