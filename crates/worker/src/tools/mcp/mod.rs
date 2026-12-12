#[cfg(test)]
use protocol::Build;

#[cfg(test)]
use super::{diff_comments, follows, proposals, pull_request, pull_requests};
#[cfg(test)]
use crate::asks::Asks;

#[cfg(test)]
mod tests;

mod called;
mod legacy;
mod served;
mod wire;
pub(super) use called::Called;
pub(super) use served::Served;
#[cfg(test)]
pub(super) use wire::{Answer, VERSION};
#[cfg(test)]
use wire::{CAPABILITIES_KEY, TASKS, Tool, VERSION_KEY};
pub(super) use wire::{Code, Headers, Reply, RpcError, Said, answer};
