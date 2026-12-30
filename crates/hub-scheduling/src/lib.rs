//! The hub decides what to send. The caller owns storage and dispatch.
#![warn(clippy::wildcard_enum_match_arm)]

mod agents;
mod asking;
mod control;
mod conversation;
#[cfg(test)]
mod deciding;
mod decision;
mod letting_go;
mod memory;
mod prompts;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod view;

pub use agents::{Agents, new_conversation_id};
pub use asking::{Answered, Due, Question, Requested};
pub use control::{Failure, Refusal, ScheduleControl};
pub use conversation::Conversation;
pub use decision::{Facts, Next, SavedSchedule, Stream, ToPrepare};
pub use letting_go::{Kept, LettingGo};
pub use memory::{InMemory, PreparedFor};
pub use prompts::{Attempt, Disposition, Ending, PromptPlan, PromptRecord, Scheduled, Submission, origin_of};
pub use protocol::client::chat_controls::{Hold, Waiting};
pub use protocol::client::prompts::Timing;
pub use protocol::worker::executions::SentCommand;
mod work;
pub use work::Work;
