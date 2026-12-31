//! MCP's Streamable HTTP, for the worker's tools and the hub's tool servers, only from this machine and only with a
//! token given to one of this worker's agents.

#[cfg(test)]
use super::Tools;
#[cfg(test)]
use super::mcp::Said;

#[cfg(test)]
mod tests;

mod answer;
mod connection;
mod discovery;
mod events;
use answer::empty;
pub(super) use answer::{AnswerBody, whole};
pub(super) use connection::serve_connection;
#[cfg(test)]
use connection::{METHOD_HEADER, Route, VERSION_HEADER, decoded, respond};

#[cfg(any(test, feature = "testing"))]
mod fixture;
#[cfg(any(test, feature = "testing"))]
pub use fixture::TestToolsV8;
