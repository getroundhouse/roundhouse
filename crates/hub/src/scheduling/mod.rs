//! Decides when to offer a chat's prompts to its worker, from what the hub has recorded.

mod connection;
mod control_error;
mod controlling;
mod controls;
mod dispatch;
mod errands;
mod handle;
mod hub_requests;
mod letting_go;
mod link;
mod owner;
mod preview;
mod residency;
#[cfg(test)]
mod tests;
mod tool_servers;

pub use control_error::ControlError;
pub(crate) use handle::{PromptEdit, PromptEditor};
pub use handle::{SchedulerHandle, SubmitError};
pub(crate) use hub_requests::RunCaller;
pub(crate) use hub_scheduling::{
    Agents, Answered, Attempt, Conversation, Disposition, Ending, PromptRecord, SavedSchedule, ScheduleControl, Stream,
};
pub use hub_scheduling::{Failure, Hold, Refusal, Submission, Timing, Waiting};
pub(crate) use letting_go::{LetGo, Why};
pub use link::Lost;
pub(crate) use owner::{blocking, prepare};
#[cfg(test)]
use protocol::client::chat_controls::ChatStatus;
#[cfg(test)]
use protocol::client::window::PromptState;
pub(crate) use residency::Running;

pub use crate::hub::Schedulers;
