#[cfg(test)]
use protocol::mcp::{Answer, Reply};
pub(super) use protocol::mcp::{Called, Code, Headers, RpcError, Said};

#[cfg(test)]
use crate::asks::Asks;

mod served;
#[cfg(test)]
mod tests;
mod wire;
pub(super) use served::Served;
pub(super) use wire::{forward, local};
