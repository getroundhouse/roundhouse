//! The app pairs and connects as it does on a phone, over TLS, to a hub listening on loopback.

#![cfg(test)]

mod fake;
mod phone;
mod stack;

pub(crate) use fake::FakeHub;

pub(crate) use phone::{Phone, TIMEOUT, id, paired_vault};
pub(crate) use stack::Stack;
