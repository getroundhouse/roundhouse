//! Finding out whether an MCP server takes a sign-in, and where. Each piece of metadata is taken only if it says it's
//! of what was asked.

#[cfg(test)]
mod tests;

mod asking;
mod found;
pub use found::Found;
mod looking;
#[cfg(test)]
use looking::FIND_WITHIN;
mod metadata;
mod reading;
mod way;
pub(crate) use way::Takes;
pub use way::{Issuer, Way};
mod well_known;
#[cfg(test)]
use well_known::{of_authorization_server, of_server};
