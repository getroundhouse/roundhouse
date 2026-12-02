use protocol::client::sessions::SessionRestartAgent;
use protocol::client::{ApiError, ClientResponse, ErrorCode};

use super::serve::{Answer, Outcome};
use super::world::World;

/// Refused as the hub refuses it, and otherwise answered with the chat as it is, since nothing here changes. So the
/// chat goes on as though its agent had been restarted.
pub(super) fn restart_agent(world: &World, asked: &SessionRestartAgent) -> Answer {
    let session = world.session(&asked.id)?;
    let running = session.agent_capabilities.as_ref().is_some_and(|agent| agent.run == asked.run);
    if running && !asked.force && session.status.counts_as_running(&session.background_tasks) {
        return Err(ApiError::new(ErrorCode::NeedsForce, "restarting the agent stops it, and it's at work"));
    }
    Ok(Outcome::reply(ClientResponse::Session(session.clone())))
}
