//! Events are normalized so clients don't parse agent formats. The hub stores each agent's raw line beside its event,
//! so the events can be rebuilt if the normalization turns out wrong.

pub use approving::{About, ApprovalChange};
pub use command::{CommandEnd, Printed};
pub use compaction::{CompactedBy, CompactionOutcome};
pub use content::{ContentBlock, Denied, LinkedImage, SkippedImage};
pub use ending::{ExitReason, TaskOutcome, TurnOutcome};
pub use failure::{Again, FailureKind, RequestFailure, Started, Try};
pub use file_change::{FileChange, Hunk, HunkLine, LineMark};
pub use notice::{NoticeLevel, SETUP_WARNING};
pub use recorded::{AgentRunState, ChatEvent, EventBody};
pub use reroute::ModelReroute;
pub use task::{AgentTask, EndedTask, InferredCommand, TaskChange, TaskKind, TaskTool};
pub use timing::{EventClock, EventTiming};
pub use tokens::TokenUsage;

#[cfg(feature = "markdown")]
mod addresses;
mod approving;
mod claims;
mod command;
mod compaction;
mod content;
pub mod diagnostic;
mod ending;
mod failure;
mod file_change;
mod filing;
mod notice;
mod recorded;
mod reroute;
mod task;
#[cfg(test)]
mod tests;
mod timing;
pub mod titles;
mod tokens;
