//! What's due is worked out from how things stand each time one of them changes, rather than from the sign-in or the
//! edit happening, so one saved as the agent starts, or while its worker's connection is down, isn't missed. On a turn,
//! what's due is only said of each server, for clients, and worked out again as the turn ends, and before each prompt.
//! The same gives a run the hub's servers again once one is added or removed, as soon as its claims say it can take
//! them.

use std::collections::BTreeSet;

use protocol::capability::Control;
use protocol::capability::setup::ToolServerState;
use protocol::model::{RunId, ToolServerId};
use protocol::worker::Delivery;
use tracing::{info, warn};

use super::had_servers::{Asks, HadServers, Running};
use super::messages::Command;
use super::{AgentRun, LiveSession, LiveState};
use crate::hub::{Hub, SessionToolServers};
use crate::tool_servers::{ServerAsSent, ServersAsSent};
use crate::worker_link::WorkerLink;

impl LiveState {
    /// Records that `run` has the server as it is `now`, as if it had been asked to connect to it again for that.
    pub(super) fn has_had(&mut self, run: RunId, id: &ToolServerId, now: ServerAsSent) {
        if let Some(had) = self.had_servers.as_mut().filter(|had| had.is_of(run)) {
            had.has_had(id, now);
        }
    }
}

impl LiveSession {
    /// Asks the session to connect its agent to the tool servers due, if any is, after whatever was asked of it before.
    pub(crate) fn wake_reconnects(&self) {
        let Ok(hub) = self.hub() else { return };
        let Some(link) = hub.running_worker(&self.workspace_id) else { return };
        // One that never says how its servers stand can still be given them.
        let Some((run, said)) = self.said_of_its_servers(&hub, &link) else { return };
        let said = said.unwrap_or_default();
        let finds = |had: &mut HadServers, now: &_, running: &_| had.look(now, &said, running).finds_anything(&said);
        if self.of_the_run(&link, run, finds) == Some(true) {
            self.ask_for_reconnects();
        }
    }

    pub(super) fn ask_for_reconnects(&self) {
        if let Err(e) = self.commands.try_send(Command::ReconnectToolServers) {
            warn!(
                name: "session.reconnects_unasked",
                session_id = %self.id,
                error = %e,
                "Couldn't ask for an agent's tool servers to be connected to again"
            );
        }
    }

    /// What asking comes to is only logged: a run that has gone has none, and one whose ask doesn't reach the agent is
    /// asked again the next time, as [`HadServers::take`] says.
    pub(super) async fn reconnect_tool_servers(&self) {
        let Ok(hub) = self.hub() else { return };
        let Some(link) = hub.running_worker(&self.workspace_id) else { return };
        let Some((run, Asks { reconnects, set })) = self.take_due(&hub, &link) else { return };
        if let Some(ids) = set {
            self.give_servers(&link, run, ids).await;
        }
        for (id, server) in reconnects {
            info!(
                name: "session.tool_server_reconnecting",
                session_id = %self.id,
                server_id = %id,
                "Asking an agent to connect to a tool server that's been signed in to or edited"
            );
            if let Err(e) = self.connect_again(&link, run, &server).await {
                // Not its message, which can be the CLI's own, and quote the person's settings.
                warn!(
                    name: "session.tool_server_not_reconnected",
                    session_id = %self.id,
                    server_id = %id,
                    code = ?e.code,
                    "Couldn't have an agent connect to a tool server again"
                );
            }
        }
        self.mark_what_waits().await;
    }

    fn take_due(&self, hub: &Hub, link: &WorkerLink) -> Option<(RunId, Asks)> {
        let (run, said) = self.said_of_its_servers(hub, link)?;
        let mut said = said.unwrap_or_default();
        if let Some(reloading) = &self.state.lock().reloading {
            reloading.starting(run, &mut said);
        }
        let due = self.of_the_run(link, run, |had, now, running| {
            let looked = had.look(now, &said, running);
            had.take(looked)
        });
        Some((run, due?))
    }

    /// The set counts as given once the agent has been asked, whatever it made of it, as a server connected to again
    /// does, so one it refuses isn't asked of it again until the hub's servers change. It isn't given again until its
    /// worker answers.
    async fn give_servers(&self, link: &WorkerLink, run: RunId, ids: BTreeSet<ToolServerId>) {
        info!(
            name: "session.tool_servers_giving",
            session_id = %self.id,
            servers = ids.len(),
            "Giving an agent the hub's MCP servers again, since one was added or removed"
        );
        let now = link.tool_servers().borrow().clone();
        let control = Control::SetToolServers { servers: ids.iter().cloned().collect() };
        let asked = match self.run_claims() {
            Some(claims) => self.control_claimed(link, control, &claims).await,
            None => Ok(Delivery::AgentNotRunning),
        };
        // Its worker answered, so the agent was asked.
        let took = matches!(asked, Ok(Delivery::Delivered)) || (asked.is_err() && link.is_open());
        if let Some(had) = self.state.lock().had_servers.as_mut().filter(|had| had.is_of(run)) {
            had.given(&ids, took.then_some(&now));
        }
        match asked {
            Ok(Delivery::Delivered) => {}
            Ok(delivery) => info!(
                name: "session.tool_servers_not_given",
                session_id = %self.id,
                ?delivery,
                "An agent wasn't given the hub's MCP servers"
            ),
            // Not its message, which can be the CLI's own, and quote the person's settings.
            Err(e) => warn!(
                name: "session.tool_servers_refused",
                session_id = %self.id,
                code = ?e.code,
                "Couldn't give an agent the hub's MCP servers"
            ),
        }
    }

    pub(super) async fn mark_what_waits(&self) {
        let Ok(hub) = self.hub() else { return };
        let marked = hub.observation_worked_out_again::<SessionToolServers>(self.observed_as(), |said| {
            let run = self.state.lock().agent.map(|agent| agent.run);
            if let Some(run) = run {
                self.mark_waiting(run, said);
            }
        });
        marked.await;
    }

    /// None where nothing tells, as while its worker's connection is down.
    pub(super) fn mark_waiting(&self, run: RunId, said: &mut [ToolServerState]) {
        let Ok(hub) = self.hub() else { return };
        let link = hub.running_worker(&self.workspace_id);
        let looked =
            link.and_then(|link| self.of_the_run(&link, run, |had, now, running| had.look(now, said, running)));
        looked.unwrap_or_default().mark(said);
    }

    fn of_the_run<T>(
        &self,
        link: &WorkerLink,
        run: RunId,
        read: impl FnOnce(&mut HadServers, &ServersAsSent, &Running) -> T,
    ) -> Option<T> {
        let now = link.tool_servers().borrow().clone();
        let mut state = self.state.lock();
        state.agent.filter(|agent| *agent == AgentRun { link: link.id, run })?;
        let running = Running { claims: state.run_claims()?.clone(), stands: state.stands() };
        let had = state.had_servers.as_mut().filter(|had| had.is_of(run))?;
        Some(read(had, &now, &running))
    }
}
