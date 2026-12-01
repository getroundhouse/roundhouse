use protocol::capability::setup::{ConnectsAgain, ServerState, ToolServerState};
use protocol::capability::{Capabilities, Control};
use protocol::model::{RunId, ToolServerId};

use crate::tool_servers::{ServerAsSent, ServersAsSent};

/// The tool servers a run has, as its worker had them as it launched, and as each was since it was asked to connect
/// again. What isn't here nothing says, as of every server of a run carried on with from an earlier hub.
pub(in super::super) struct HadServers {
    run: RunId,
    had: ServersAsSent,
}

pub(in super::super) struct Running {
    pub(in super::super) claims: Capabilities,
    pub(in super::super) on_a_turn: bool,
}

impl Running {
    /// Connecting can end its calls to a server it's connected to, and it takes nothing the person sends meanwhile, so
    /// a turn isn't cut into.
    pub(super) fn is_asked_now(&self) -> bool {
        !self.on_a_turn
    }
}

#[derive(Default)]
pub(in super::super) struct Looked {
    /// Those it hasn't had as they are, and has, or is to connect to now.
    had: Vec<Had>,
    /// Those it's to connect to once its turn ends, which is what clients are told of each.
    waiting: Vec<ToolServerId>,
}

struct Had {
    id: ToolServerId,
    now: ServerAsSent,
    by_connecting: Option<ToolServerState>,
}

impl Looked {
    pub(in super::super) fn finds_anything(&self, said: &[ToolServerState]) -> bool {
        !self.had.is_empty() || said.iter().any(|said| said.connects_again != self.waits(said))
    }

    pub(in super::super) fn mark(&self, said: &mut [ToolServerState]) {
        for said in said {
            said.connects_again = self.waits(said);
        }
    }

    fn waits(&self, said: &ToolServerState) -> Option<ConnectsAgain> {
        let id = said.hubs.as_ref()?;
        self.waiting.contains(id).then_some(ConnectsAgain::WhenItsTurnEnds)
    }
}

impl HadServers {
    pub(in super::super) fn new(run: RunId, had: ServersAsSent) -> Self {
        Self { run, had }
    }

    pub(in super::super) fn is_of(&self, run: RunId) -> bool {
        self.run == run
    }

    pub(in super::super) fn look(&self, now: &ServersAsSent, said: &[ToolServerState], running: &Running) -> Looked {
        let mut looked = Looked::default();
        for said in said {
            let Some(id) = &said.hubs else { continue };
            let Some(now) = now.of(id) else { continue };
            let had = self.had.of(id);
            if had == Some(now) {
                continue;
            }
            let has = |by_connecting| Had { id: id.clone(), now: now.clone(), by_connecting };
            match due(now, had, said, &running.claims) {
                Due::Nothing => looked.had.push(has(None)),
                Due::Connecting if running.is_asked_now() => looked.had.push(has(Some(said.clone()))),
                Due::Connecting => looked.waiting.push(id.clone()),
                Due::NotKnown => {}
            }
        }
        looked
    }

    /// What it's to connect to counts as had only once the ask reaches the agent, whatever connecting comes to, so each
    /// is asked for until an ask does.
    pub(in super::super) fn take(&mut self, looked: Looked) -> Vec<(ToolServerId, ToolServerState)> {
        let mut due = Vec::new();
        for Had { id, now, by_connecting } in looked.had {
            match by_connecting {
                Some(server) => due.push((id, server)),
                None => self.had.set(id, now),
            }
        }
        due
    }

    pub(in super::super) fn has_had(&mut self, id: &ToolServerId, now: ServerAsSent) {
        self.had.set(id.clone(), now);
    }
}

enum Due {
    /// It has it.
    Nothing,
    Connecting,
    /// Not known until the run says how it stands. One it can't be asked to connect to stays so as long as it runs.
    NotKnown,
}

fn due(now: &ServerAsSent, had: Option<&ServerAsSent>, said: &ToolServerState, claims: &Capabilities) -> Due {
    match said.state {
        ServerState::Failed | ServerState::NeedsSignIn => {
            let reconnects = Control::Reconnect { server: said.name.clone() }.allowed(claims);
            if reconnects { Due::Connecting } else { Due::NotKnown }
        }
        ServerState::Connected => {
            // Its calls go as the server is, wherever it is, so only the tools it lists may be others.
            let lists_others = had.is_some_and(|had| now.lists_other_tools_than(had));
            let reloads = Control::Reload { server: said.name.clone() }.allowed(claims);
            if lists_others && reloads { Due::Connecting } else { Due::Nothing }
        }
        ServerState::Starting | ServerState::Disabled | ServerState::Unknown => Due::NotKnown,
    }
}
