//! The hub decides what to send and what to show from the same facts. The caller owns storage and dispatch.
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

pub use agents::Agents;
pub use asking::{Answered, Due, Question, Requested};
pub use control::{Refusal, SessionControl};
pub use conversation::Conversation;
pub use decision::{Ended, Facts, Next, SavedSession, Stream, ToPrepare};
pub use letting_go::{Kept, LettingGo};
pub use memory::{InMemory, PreparedFor};
pub use prompts::{Attempt, Disposition, Ending, PromptRecord, Submission, origin_of};
pub use protocol::client::chat_view::{
    ChatStatus as SessionStatus, ChatView as SessionView, Failure, Hold, PromptState, PromptView, Timing, Unconfirmed,
    Waiting,
};
pub use protocol::worker::sessions::SentCommand;
pub use view::Summary;
