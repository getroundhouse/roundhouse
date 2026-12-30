mod client;
#[cfg(test)]
mod tests;

pub(crate) use agent_interface::REPLY_WAIT;
pub(crate) use client::{Dialect, Rpc, RpcReply, refused};
