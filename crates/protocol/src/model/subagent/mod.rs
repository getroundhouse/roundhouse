//! The hub keeps a subagent's record as it records the events that say, so a client can show one without reading its
//! work.

mod lately;
mod record;
mod recorded;
#[cfg(test)]
mod tests;

pub use record::{Lately, LatelyCall, LatelyResult, Said, Subagent, SubagentStatus};
pub use recorded::TouchedSubagents;
