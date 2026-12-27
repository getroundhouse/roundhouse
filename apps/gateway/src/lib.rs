//! Carries HTTPS to hubs at their public names. It reads the hostname from the start of each TLS connection, looks up
//! that hub's iroh key in DNS, dials the hub and copies bytes both ways. TLS ends at the hub, so it can't read them.

#![warn(clippy::wildcard_enum_match_arm)]

mod args;
mod carry;
mod hello;
mod hubs;
mod pass;
mod places;
mod run;
mod serve;

pub use args::Args;
pub use hubs::Hubs;
pub use places::EACH_ADDRESS;
pub use run::run;
pub use serve::serve;
