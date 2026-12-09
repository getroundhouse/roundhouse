#[cfg(test)]
use protocol::model::Settlement;

#[cfg(test)]
use super::SessionLog;

#[cfg(test)]
mod tests;

mod settlement;
pub use settlement::{PromptAt, PromptState, Settled};
