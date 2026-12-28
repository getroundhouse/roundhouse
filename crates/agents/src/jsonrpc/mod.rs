mod client;
#[cfg(test)]
mod tests;

pub use client::REPLY_WAIT;
pub(crate) use client::{Dialect, Rpc, RpcReply, refused};
