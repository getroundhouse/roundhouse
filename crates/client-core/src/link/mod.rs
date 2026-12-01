//! Every client reconnects to its hub by the same rule. A failure that trying again can't fix, such as a revoked
//! token, waits for a person to ask again, and any other is tried again after a wait that doubles. A connection that
//! goes is made again at once, and a new connection that doesn't catch up on the records is dropped.

mod connect;
mod handle;
mod linker;
mod state;
#[cfg(test)]
mod tests;
mod waits;

pub use connect::{Connect, Lost, Refused};
pub use handle::Link;
pub use state::LinkState;
pub use waits::Waits;
