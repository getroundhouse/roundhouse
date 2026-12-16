//! An ordinary question stays in the transcript. Native questions and tool approvals share a panel above
//! the composer. Only that panel accepts a secret or grants permission to use a tool.

mod card;
mod choice;
mod panel;

pub use card::{QuestionCard, QuestionEdit, QuestionPages};
pub use panel::QuestionPanel;
#[cfg(any(test, feature = "testing"))]
pub(crate) use panel::SETTLE;
pub(crate) use panel::{AroundRequest, Asks, ToolUse};
