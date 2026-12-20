//! A hub installed as a service. Each service manager's files are built on every platform, as
//! `docs/standards/platforms.md` asks, since they need none.

mod definition;
mod definition_file;
pub mod launchd;
mod manager;
mod starting;
pub mod systemd;

#[cfg(test)]
use definition::escaping;
pub use definition::{ARGUMENTS, Service};
pub use definition_file::{Definition, Served, installed_for, installed_for_another};
pub use manager::Manager;
