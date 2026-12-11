//! The app pairs and connects as it does on a phone, over TLS, to a hub listening on loopback.

#![cfg(test)]

mod hub;
mod phone;
mod test_daemon;

pub(crate) use hub::{den, paired};
pub(crate) use phone::{Phone, TIMEOUT, asleep, id, pair_in, paired_vault};
pub(crate) use test_daemon::TestDaemon;
