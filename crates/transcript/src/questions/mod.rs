//! The agent's questions arrive as a request for approval, but what they need is an answer: allowing one without an
//! answer tells the agent the user didn't reply. A request to use a tool is asked in the same panel, as a question the
//! panel makes itself, whose answer allows or denies it.

mod choice;
mod panel;

pub use panel::QuestionPanel;
#[cfg(any(test, feature = "testing"))]
pub(crate) use panel::SETTLE;
pub(crate) use panel::{AroundRequest, Asks, ToolUse};
