//! The hub names the servers by ID, and the worker gives each as it serves it, since only it knows where.

use std::sync::Arc;

use agents::{AgentProcess, HubToolServer};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{SessionId, ToolServerId};
use protocol::worker::WorkerResponse;
use tracing::warn;

use super::State;
use super::agent::answered;

/// The run's servers are the ones given before it reports any after, so what it reports names each of the hub's, and
/// they're put back if the agent doesn't take them.
pub(super) async fn set(
    state: &State,
    session_id: &SessionId,
    agent: Arc<dyn AgentProcess>,
    ids: &[ToolServerId],
) -> Result<WorkerResponse, ApiError> {
    let Some(served) = state.tools.addresses().await else {
        return Err(ApiError::new(ErrorCode::Worker, "the worker doesn't serve the hub's MCP servers"));
    };
    let hubs = of(&served.servers, ids, session_id);
    let Some(given) = state.agents.lock().get(session_id).map(|running| running.tools.clone()) else {
        return Ok(WorkerResponse::AgentNotRunning);
    };
    let before = match given.lock().as_mut() {
        Some(tools) => std::mem::replace(&mut tools.hubs, hubs.clone()),
        None => return Err(ApiError::new(ErrorCode::Worker, "the agent was started without the hub's MCP servers")),
    };
    let handed = agent.set_tool_servers(hubs).await;
    if handed.is_err()
        && let Some(tools) = given.lock().as_mut()
    {
        tools.hubs = before;
    }
    answered(handed, &*agent)
}

/// In the hub's order. The hub sends a set only once the worker has the servers in it, so one it doesn't serve has
/// gone since.
fn of(served: &[HubToolServer], ids: &[ToolServerId], session_id: &SessionId) -> Vec<HubToolServer> {
    let mut hubs = Vec::new();
    for id in ids {
        if let Some(hub) = served.iter().find(|hub| hub.id == *id) {
            hubs.push(hub.clone());
        } else {
            warn!(
                name: "agent.tool_server_unserved",
                %session_id,
                server_id = %id,
                "An agent wasn't given one of the hub's MCP servers, since the worker no longer serves it"
            );
        }
    }
    hubs
}
