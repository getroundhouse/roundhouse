//! Reads issues and pull requests by number, for the chips a chat's links are drawn as.

mod parse;
pub(crate) use parse::{checks, pull_request_reference, summary};
mod query;
pub(crate) use query::pull_request_summary;
mod read;
pub use read::ReferencesRead;
#[cfg(test)]
mod tests;
