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
#[cfg(test)]
mod tests;
mod tool_servers;

pub use control_error::ControlError;
pub use handle::{SessionHandle, SubmitError};
pub(crate) use hub_requests::{Calling, RunCaller};
pub(crate) use hub_scheduling::{
    Agents, Answered, Attempt, Conversation, Disposition, Ended, Ending, PromptRecord, SavedSession, SessionControl,
};
pub use hub_scheduling::{
    Failure, Hold, PromptState, PromptView, Refusal, SessionStatus, SessionView, Submission, Timing, Unconfirmed,
    Waiting,
};
pub(crate) use letting_go::{LetGo, Why};
pub use link::Lost;
pub(crate) use owner::{Running, blocking, prepare};

pub use crate::hub::SessionOwners;
