//! Has a run's agent connect again to the tool servers someone has signed in to or edited since it had them, and gives
//! it the hub's servers again once one is added or removed. What's due is worked out from how things stand each time
//! the chat decides, so a change made while an agent starts or its machine is away isn't missed.

use std::collections::BTreeSet;

use hub_scheduling::{SessionControl, Stream};
use protocol::capability::Control;
use protocol::capability::setup::ToolServerState;
use protocol::client::ApiError;
use protocol::model::{RunId, SessionId, ToolServerId};
use protocol::worker::sessions::Foreground;
use tokio::sync::oneshot;
use tokio::sync::oneshot::error::TryRecvError;
use tracing::{info, warn};

use super::ControlError;
use super::controls::{Answer, Asking};
use super::dispatch::Dispatch;
use super::link::Link;
use crate::session::{Asks, HadServers, Looked, Running, Stands, connecting};
use crate::tool_servers::{ServerAsSent, ServersAsSent};

#[derive(Default)]
pub(super) struct RunServers {
    had: Option<HadServers>,
    /// The worker's, as of the last command that could launch an agent.
    at_launch: ServersAsSent,
    /// Nothing more is asked until each of these has its answer.
    asked: Vec<(Asked, oneshot::Receiver<Answer>)>,
    /// What to tell clients of those that wait for the turn to end.
    looked: Option<Looked>,
}

enum Asked {
    Connecting(ToolServerId, ServerAsSent),
    Set(BTreeSet<ToolServerId>, ServersAsSent),
}

impl RunServers {
    pub(super) fn launching_with(&mut self, now: &ServersAsSent) {
        self.at_launch.clone_from(now);
    }

    /// The last look, if clients have yet to be told what it found.
    pub(super) fn take_looked(&mut self) -> Option<Looked> {
        self.looked.take()
    }

    /// Before the chat decides, so what this asks can go at once.
    pub(super) fn look(&mut self, dispatch: &mut Dispatch, link: &Link, now: &ServersAsSent, said: &[ToolServerState]) {
        self.hear();
        let Some((run, running)) = dispatch.running(link) else { return };
        if !self.had.as_ref().is_some_and(|had| had.is_of(run)) {
            self.had = Some(if dispatch.launched_run() == Some(run) {
                HadServers::launched(run, self.at_launch.clone())
            } else {
                HadServers::not_known(run)
            });
        }
        let Some(had) = &mut self.had else { return };
        let looked = had.look(now, said, &running);
        if looked.marks(said) {
            self.looked = Some(looked);
        }
        if !self.asked.is_empty() {
            return;
        }
        let Asks { reconnects, set } = had.take(had.look(now, said, &running));
        let set = set.map(|ids| {
            let servers = ids.iter().cloned().collect();
            (Asked::Set(ids, now.clone()), Control::SetToolServers { servers })
        });
        let connecting = reconnects.into_iter().filter_map(|(id, server)| {
            Some((Asked::Connecting(id.clone(), now.of(&id)?.clone()), connecting(&server).ok()??))
        });
        for (asked, control) in set.into_iter().chain(connecting) {
            asked.log(&dispatch.chat.id);
            let (answer, answered) = oneshot::channel();
            dispatch.hold(Asking::of_its_run(control), answer);
            self.asked.push((asked, answered));
        }
    }

    /// One the agent was asked counts as had whatever came of it, so it isn't asked the same again.
    fn hear(&mut self) {
        for (asked, mut answered) in std::mem::take(&mut self.asked) {
            let answer = match answered.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) => {
                    self.asked.push((asked, answered));
                    continue;
                }
                Err(TryRecvError::Closed) => Err(ControlError::NotSent),
            };
            let reached = match &answer {
                Ok(()) | Err(ControlError::Refused(_) | ControlError::Unconfirmed(_)) => true,
                Err(
                    ControlError::NotRunning
                    | ControlError::Gone
                    | ControlError::AfterTheTurn
                    | ControlError::NotSent
                    | ControlError::Stopped
                    | ControlError::Submit(_),
                ) => false,
            };
            if let Err(error) = answer {
                // Not its message, which can come from the CLI and quote the person's settings.
                let code = ApiError::from(error).code;
                warn!(name: "session.tool_server_not_reconnected", ?code, "Couldn't give an agent a changed MCP server");
            }
            let Some(had) = &mut self.had else { continue };
            match asked {
                Asked::Connecting(id, server) if reached => had.has_had(&id, server),
                Asked::Connecting(..) => {}
                Asked::Set(ids, servers) => had.given(&ids, reached.then_some(&servers)),
            }
        }
    }
}

impl Asked {
    fn log(&self, chat: &SessionId) {
        match self {
            Self::Connecting(server, _) => info!(
                name: "session.tool_server_reconnecting",
                session_id = %chat,
                server_id = %server,
                "Asking an agent to connect to an MCP server that's been signed in to or edited"
            ),
            Self::Set(servers, _) => info!(
                name: "session.tool_servers_giving",
                session_id = %chat,
                servers = servers.len(),
                "Giving an agent the hub's MCP servers again, since one was added or removed"
            ),
        }
    }
}

impl Dispatch {
    /// The run that can be asked something now, as its worker says it stands.
    fn running(&mut self, link: &Link) -> Option<(RunId, Running)> {
        let facts = self.facts_on(Some(link)).ok()?;
        if facts.stream != Stream::CaughtUp || matches!(facts.saved.control, SessionControl::Stopping { .. }) {
            return None;
        }
        let (execution, run) = (facts.saved.execution.as_ref()?, facts.saved.run()?);
        let on_a_turn = execution.foreground != Foreground::Idle || facts.saved.has_pending();
        let stands = Stands { on_a_turn, in_the_background: !execution.tasks.is_empty() };
        Some((run.id, Running { claims: run.capabilities.clone()?, stands }))
    }
}
