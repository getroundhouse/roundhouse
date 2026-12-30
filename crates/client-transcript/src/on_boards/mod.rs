//! What's being designed and isn't decided, built as it would be, for boards only. Nothing but a board uses it, and a
//! board uses each piece of it, as the policy tests hold, so what's chosen moves out of here and the rest is deleted.

mod approvals;
mod background;
mod cards;
mod chat;
mod connected_computers;
mod connection;
mod diagnostics;
mod markdown_question;
mod mcp_confirmation;
mod mcp_forms;
mod mcp_history;
mod outline;
mod plan;
mod questions;
mod recovery;
mod repeated_calls;
mod resolved;
mod switching_agents;
mod turn;

pub use approvals::{
    ApprovalChat, ApprovalWindow, Placement, ToolRequest, ToolReview, answered_tool, approval_chat, approval_window,
    command_review, excerpt, review_at, tool_review, waiting_to_review,
};
pub use background::{Background, background};
pub use cards::{Entry, History, badge_question, badge_reminder, entry, history};
pub use chat::{allow_app, failed_step, from_a_chat, quiet_prompt, refused_step, working, yours};
pub use connected_computers::{CommandReview, Computer, ComputerStep, RequestView, computer_request, computer_step};
pub use connection::{
    ChatTab, ConnectionView, FirstRead, connection_popover, connection_tabs, connection_view, first_read,
};
pub use diagnostics::{DiagnosticView, diagnostics, title_diagnostics};
pub use markdown_question::{QuestionMarkdown, markdown_question};
pub use mcp_confirmation::{Confirmation, confirmation, draft_message, pending_servers, sharing_answers};
pub use mcp_forms::{ServerForm, server_form};
pub use mcp_history::{ServerDecision, server_history};
pub use outline::{OutlineReading, outline_sample};
pub use plan::plan_tab;
pub use questions::{Answer, PastQuestion, QuestionView, Withdrawn, answer, past_question, withdrawn_question};
pub use recovery::{Recovery, request_failure};
pub use repeated_calls::{RepeatedCalls, repeated_calls};
pub use resolved::{GoalOutcome, GoalProgress, goal_history, goal_thread};
pub use switching_agents::{Handoff, agent_change};
pub use turn::{Turn, models_in_turn, rerouted};

pub use crate::diagnostics::TitleExample;
