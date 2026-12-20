//! One loopback listener for the life of one app-server. Its credential command runs on the worker, including on a
//! local launch. Only the helper gets an access token and only through the socket, never in argv or an environment.

mod command;
mod listener;
mod reporting;
#[cfg(test)]
mod tests;

pub use command::print_credential;
pub(super) use command::{PROVIDER, failure};
pub(super) use listener::{Credential, start};
