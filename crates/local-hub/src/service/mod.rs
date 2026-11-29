//! A hub installed as a service: what the service runs, and how each service manager is told it, launchd on a Mac and
//! systemd on Linux, each in a module of its own that alone knows its files. Windows has none yet. What each writes is
//! built everywhere, as `docs/standards/platforms.md` asks, since it needs no platform.

mod definition;
pub mod launchd;
pub mod systemd;

#[cfg(test)]
use definition::escaping;
pub use definition::{ARGUMENTS, Service};
