mod client;
#[cfg(test)]
mod tests;

pub(crate) use client::{Dialect, REPLY_WAIT, Rpc, RpcReply, refused};
