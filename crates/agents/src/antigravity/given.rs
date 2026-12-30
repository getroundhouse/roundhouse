//! `agy` takes other servers as the session is resumed in the same process: it connects to those added, drops those a
//! resume gave that it leaves out, and keeps the conversation and what runs in the background. Mid-turn the resume ends
//! the turn as cancelled, so a set waits for the turn to end.

use std::sync::Arc;

use super::control::between_endings;
use super::running::Shared;
use crate::{AgentError, HubToolServer};

pub(super) async fn set(shared: &Arc<Shared>, hubs: Vec<HubToolServer>) -> Result<(), AgentError> {
    let _ordered = shared.controls.lock().await;
    let (session_id, _) = between_endings(shared, |state| {
        if state.in_turn() || !state.waiting.is_empty() {
            return Err(AgentError::AfterTheTurn);
        }
        state.session_id.clone().ok_or(AgentError::Exited)
    })
    .await?;
    let had = match shared.tools.lock().as_mut() {
        Some(tools) => std::mem::replace(&mut tools.hubs, hubs),
        None => return Err(AgentError::UnknownRequest("the agent was started without the hub's MCP servers".into())),
    };
    let resumed = super::launch::resume(shared, &session_id).await;
    if resumed.is_err()
        && let Some(tools) = shared.tools.lock().as_mut()
    {
        tools.hubs = had;
    }
    resumed
}
