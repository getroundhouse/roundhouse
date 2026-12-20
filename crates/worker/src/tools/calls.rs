use protocol::model::{AskKey, ToolUseId};

/// The key of an ask that changes something, so the hub does it once however often the worker asks: the agent's call,
/// when its CLI names it, or else a new one the worker makes.
pub(super) fn key_of(call: Option<&ToolUseId>) -> AskKey {
    call.map_or_else(|| AskKey::from(uuid::Uuid::new_v4().to_string()), |call| call.as_str().into())
}
