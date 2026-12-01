#[cfg(test)]
use crate::Agents;
#[cfg(test)]
use protocol::model::Records;

#[cfg(test)]
mod tests;

mod folding;
mod subscription;
pub(super) use folding::Folding;
pub use subscription::RecordsFeed;
