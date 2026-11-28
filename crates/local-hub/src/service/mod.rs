//! A hub installed as a service: what the service runs, how each service manager is told it, launchd on a Mac and
//! systemd on Linux, each in a module of its own that alone knows its files, and whether one runs a data directory's
//! hub, which a client never starts a hub in place of. Windows has none yet. What each writes and reads is built
//! everywhere, as `docs/standards/platforms.md` asks, since it needs no platform.

mod definition;
mod definition_file;
pub mod launchd;
mod manager;
mod starting;
pub mod systemd;

#[cfg(test)]
use definition::escaping;
pub use definition::{ARGUMENTS, Service};
pub use definition_file::{Definition, installed_for};
pub use manager::Manager;
