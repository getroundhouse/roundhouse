//! One item per recorded fact or message block. Only indexed evidence can change an earlier item.
mod assembly;
mod body;
mod command;
mod links;

pub use assembly::{Input, Link, Preview, context_only, full_item, item, member_count};
pub use links::{apply, outcome};
pub use protocol::client::reader::Delivery;
#[cfg(test)]
mod tests;
