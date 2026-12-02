//! Making a build's copy of the daemon, the first time a client of that build starts a hub.

#[cfg(test)]
mod tests;

mod publishing;

pub(super) use publishing::{publish_copy, temporary_prefix};
