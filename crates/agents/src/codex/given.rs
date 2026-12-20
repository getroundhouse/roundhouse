//! Codex takes other servers only as an idle thread is resumed after `thread/unsubscribe`, as "While an agent runs" in
//! `docs/reference/codex-cli.md` says. Mid-turn it ignores the resume, and the resume kills the thread's background
//! commands, so a set waits for neither to be running.

use protocol::capability::setup::ServerName;
use protocol::event::{EventBody, NoticeLevel};
use serde_json::json;

use super::launch::configuration;
use super::running::Shared;
use crate::{AgentError, HubToolServer};

pub(super) async fn set(shared: &Shared, hubs: Vec<HubToolServer>) -> Result<(), AgentError> {
    let _ordered = shared.controls.lock().await;
    let (thread, settings) = {
        let state = shared.state.lock();
        let busy = state.turn.is_some()
            || state.sending.is_some()
            || !state.untaken.is_empty()
            || state.asking()
            || state.compaction.is_some();
        if busy {
            return Err(AgentError::AfterTheTurn);
        }
        (state.thread.clone().ok_or(AgentError::Exited)?, state.settings.clone())
    };
    if super::terminals::any_at_all(shared, &thread).await? {
        return Err(AgentError::AfterTheTurn);
    }
    let mut opened = shared.opened.lock().clone().ok_or(AgentError::Exited)?;
    let Some(tools) = opened.tools.as_mut() else {
        return Err(AgentError::UnknownRequest("the agent was started without the hub's MCP servers".into()));
    };
    let kept = |name: &ServerName| hubs.iter().any(|hub| hub.name == *name);
    let gone: Vec<ServerName> = tools.hubs.iter().map(|had| had.name.clone()).filter(|name| !kept(name)).collect();
    tools.hubs = hubs;
    let mut params = configuration(&opened, &settings);
    params["threadId"] = json!(thread);
    params["excludeTurns"] = json!(true);
    match shared.rpc.ask("thread/unsubscribe", json!({"threadId":thread})).await {
        Ok(_) => {}
        Err(error) if super::rpc::refused(&error) => return Err(error),
        Err(error) => return lost(shared, error).await,
    }
    // Before the resume, so what Codex says of the servers as the thread opens again comes after it.
    super::tool_servers::resuming(shared, &gone).await;
    let resumed = match shared.rpc.ask("thread/resume", params).await {
        Ok(response) => response,
        Err(error) => return lost(shared, error).await,
    };
    if let Err(error) = super::launch::check_provider(&opened, &resumed) {
        return lost(shared, error).await;
    }
    if resumed["thread"]["id"].as_str() != Some(thread.0.as_str()) {
        return lost(shared, AgentError::Failed("Codex resumed another thread".into())).await;
    }
    *shared.opened.lock() = Some(opened);
    Ok(())
}

/// Once unsubscribed, the process may hear nothing more of the thread, so it's stopped, and the chat's next prompt
/// starts the agent again.
async fn lost(shared: &Shared, error: AgentError) -> Result<(), AgentError> {
    let message = error.to_string();
    shared.run.event(EventBody::Notice { level: NoticeLevel::Error, message, subagent: None }, None).await;
    shared.run.stop().await;
    Err(error)
}
