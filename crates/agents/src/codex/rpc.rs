use crate::AgentError;
pub(super) use crate::jsonrpc::{Dialect, REPLY_WAIT, Rpc, refused};

/// Only Codex's words tell this from another refusal. If they change, it's taken as another refusal, which is safe
/// but slower to recover from.
pub(super) fn no_active_turn(error: &AgentError) -> bool {
    matches!(error, AgentError::Refused(message) if message.starts_with("no active turn"))
}
