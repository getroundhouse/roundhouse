//! Registering, by RFC 7591, with an authorization server that doesn't take the client document. MCP's spec of
//! 2026-07-28 deprecates it, so it's here only until services take the document. A service may have no way to delete a
//! registration, so one is kept and used again until the service has forgotten it.

#[cfg(test)]
mod tests;

mod answer;
pub(crate) use answer::NO_SECRET;
mod client;
pub use client::{Client, TakenAs};
mod client_metadata;
pub(crate) use client_metadata::client_metadata;
mod registration;
pub use registration::Registration;
