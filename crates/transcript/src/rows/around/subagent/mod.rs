//! A chat holds only the agent's own events, so a subagent's work is drawn from its record.

mod lately;
mod named;
pub(in crate::rows) use named::Names;

mod calls;
pub(in crate::rows) use calls::Subagent;
