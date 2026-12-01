//! Whoever asks: the person, for one that can't be reached or whose tools changed, and the hub, once the person has
//! signed in to one or edited it.

use std::collections::BTreeSet;

use protocol::capability::Control;
use protocol::capability::setup::{ServerName, ServerState, ToolServerState};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::RunId;
use protocol::worker::Delivery;

use super::{AgentRun, LiveSession};
use crate::hub::{Hub, SessionToolServers};
use crate::worker_link::WorkerLink;

/// It says each is starting as it's asked, but only after its worker's answer, and until then what it last said doesn't
/// show that it's been asked.
pub(super) struct Reloading {
    run: RunId,
    asked: BTreeSet<ServerName>,
}

impl Reloading {
    pub(super) fn of(run: RunId) -> Self {
        Self { run, asked: BTreeSet::new() }
    }

    /// Marks as starting those of `said` the run has been asked to connect to since starting, as it's about to say they
    /// are.
    pub(super) fn starting(&self, run: RunId, said: &mut [ToolServerState]) {
        for server in said.iter_mut().filter(|said| self.run == run && self.asked.contains(&said.name)) {
            server.state = ServerState::Starting;
        }
    }
}

impl LiveSession {
    /// Asks the agent to connect to `server` again, after whatever was asked of the session before. No run is started
    /// for it.
    pub(super) async fn reload_tool_server(&self, server: &ServerName) -> Result<(), ApiError> {
        let hub = self.hub()?;
        let link = hub.running_worker(&self.workspace_id).ok_or_else(not_running)?;
        let (run, said) = self.said_of_its_servers(&hub, &link).ok_or_else(not_running)?;
        let server = said
            .iter()
            .flatten()
            .find(|said| said.name == *server)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "the agent hasn't said it has that MCP server"))?;
        self.connect_again(&link, run, server).await
    }

    /// Asks the agent to connect to the server again, unless it says it's starting, or it has been asked to and hasn't
    /// said anything since. An ask that reached the agent counts as having had the server as it is, so it isn't asked
    /// again: one it took, and one it refused, as Codex refuses one it can't connect to. One that didn't reach it
    /// doesn't count.
    pub(super) async fn connect_again(
        &self,
        link: &WorkerLink,
        run: RunId,
        server: &ToolServerState,
    ) -> Result<(), ApiError> {
        let name = server.name.clone();
        let control = match server.state {
            ServerState::Connected => Control::Reload { server: name.clone() },
            ServerState::Failed | ServerState::NeedsSignIn => Control::Reconnect { server: name.clone() },
            // Doing what it was asked, whoever asked.
            ServerState::Starting => return Ok(()),
            ServerState::Disabled => return Err(conflict("that MCP server is turned off in the CLI's own settings")),
            ServerState::Unknown => return Err(conflict("the agent hasn't said how that MCP server is")),
        };
        let claims = self.run_claims().ok_or_else(not_running)?;
        if !control.allowed(&claims) {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "the agent can't connect to that MCP server again"));
        }
        let now = server.hubs.as_ref().and_then(|id| Some((id, link.tool_servers().borrow().of(id)?.clone())));
        {
            let mut state = self.state.lock();
            if state.agent != Some(AgentRun { link: link.id, run }) {
                return Err(not_running());
            }
            let reloading = state.reloading.get_or_insert_with(|| Reloading::of(run));
            if reloading.run != run {
                *reloading = Reloading::of(run);
            }
            // Asked when its worker may have had it as it was before, so nothing of how it has it now is had by that.
            if !reloading.asked.insert(name.clone()) {
                return Ok(());
            }
        }
        let asked = self.control_claimed(link, control, &claims).await.map_err(|e| {
            // Only a hub that doesn't know a client's request says so to it.
            if e.code == ErrorCode::Unsupported { ApiError::new(ErrorCode::Worker, e.message) } else { e }
        });
        let had = |now: Option<(&_, _)>| {
            if let Some((id, now)) = now {
                self.state.lock().has_had(run, id, now);
            }
        };
        let refused = match asked {
            Ok(Delivery::Delivered) => {
                had(now);
                return Ok(());
            }
            Ok(Delivery::AgentNotRunning) => not_running(),
            Ok(Delivery::AfterTheTurn) => conflict("the agent won't connect to it again while its turn runs"),
            // Its worker answered, so the agent was asked.
            Err(e) if link.is_open() => {
                had(now);
                e
            }
            Err(e) => e,
        };
        if let Some(reloading) = self.state.lock().reloading.as_mut().filter(|reloading| reloading.run == run) {
            reloading.asked.remove(&name);
        }
        Err(refused)
    }

    /// Notes that the run said its servers, which says from then on what it was asked of them before.
    pub(super) fn said_its_servers(&self, run: RunId) {
        self.state.lock().reloading.take_if(|reloading| reloading.run == run);
    }

    pub(super) fn said_of_its_servers(
        &self,
        hub: &Hub,
        link: &WorkerLink,
    ) -> Option<(RunId, Option<Vec<ToolServerState>>)> {
        let agent = self.state.lock().agent.filter(|agent| agent.link == link.id)?;
        // Forgotten as another run starts, so it's this one's, while this one is current after too.
        let said = hub.observation_value::<SessionToolServers>(&self.observed_as());
        self.state.lock().agent.filter(|now| *now == agent)?;
        Some((agent.run, said))
    }
}

fn not_running() -> ApiError {
    conflict("the chat's agent isn't running")
}

fn conflict(why: &str) -> ApiError {
    ApiError::new(ErrorCode::Conflict, why)
}
