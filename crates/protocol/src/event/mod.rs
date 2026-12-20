//! Events are normalized so clients don't parse agent formats. The hub stores each agent's raw line beside its event,
//! so the events can be rebuilt if the normalization turns out wrong.

pub use approving::ApprovalChange;
pub use compaction::{CompactedBy, CompactionOutcome};
pub use content::{ContentBlock, Denied, LinkedImage, SkippedImage};
pub use ending::{ExitReason, TaskOutcome, TurnOutcome};
pub use failure::{Again, FailureKind, RequestFailure};
pub use file_change::{FileChange, Hunk, HunkLine, LineMark};
pub use task::{AgentTask, EndedTask, TaskChange, TaskKind, TaskTool};
pub use tokens::TokenUsage;

#[cfg(feature = "markdown")]
mod addresses;
mod approving;
mod claims;
mod compaction;
mod content;
pub mod diagnostic;
mod ending;
mod failure;
mod file_change;
mod filing;
mod task;
mod tokens;

mod recorded;
#[cfg(test)]
mod tests;
pub use recorded::{AgentRunState, EventBody, EventClock, EventTiming, ModelReroute, NoticeLevel, SessionEvent};
