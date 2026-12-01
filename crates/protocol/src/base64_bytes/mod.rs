//! Bytes that travel as base64 text, since a frame is JSON.

#[cfg(test)]
mod tests;

mod coding;
mod types;

pub(crate) use coding::{Base64Visitor, decode, encode};
pub(crate) use types::base64_bytes;
