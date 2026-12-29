#[cfg(test)]
use protocol::model::Records;

#[cfg(test)]
use crate::Agents;

#[cfg(test)]
mod tests;

mod folding;
mod required;
mod subscription;
pub(super) use folding::Folding;
pub use subscription::RecordsFeed;
