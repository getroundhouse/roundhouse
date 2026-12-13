//! The hub's tool servers, which agents reach through their worker, so the key each takes is the worker's to send and
//! no agent has it. A server's 401 or 403 isn't passed on, since a CLI reads it as its own session's header rejected,
//! so the agent is told in words instead.

#[cfg(test)]
mod tests;

mod failure;
mod forwarding;
mod headers;
mod message;
mod observing;
mod passed_on;
mod path;
mod server;
mod under_way;
mod upstream;

use failure::{Failure, Sent};
pub(super) use forwarding::{Asked, METHODS};
pub(super) use passed_on::PassedOn;
pub(super) use path::server_in;
pub(crate) use server::Proxy;
use server::Target;
use under_way::UnderWay;
use upstream::Upstream;
