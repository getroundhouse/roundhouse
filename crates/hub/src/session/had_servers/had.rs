use std::collections::BTreeSet;

use protocol::capability::setup::{ConnectsAgain, ServerState, Taken, ToolServerState};
use protocol::capability::{Capabilities, Control};
use protocol::model::{RunId, ToolServerId};

use crate::tool_servers::{ServerAsSent, ServersAsSent};

/// The tool servers a run has, as its worker had them as it launched, and as each was since it was asked to connect
/// again. What isn't here nothing says, as of every server of a run carried on with from an earlier hub.
pub(crate) struct HadServers {
    run: RunId,
    had: ServersAsSent,
    /// The hub's servers it was given, at launch or by the last set it took. `None` where nothing says, as of a run
    /// carried on with from an earlier hub, which isn't given a set, since some agents stop work to take one.
    given: Option<BTreeSet<ToolServerId>>,
    /// The set it's being given, until its worker answers, so it isn't given twice.
    giving: Option<BTreeSet<ToolServerId>>,
}

/// Whether the agent is on a turn, and whether anything of its runs in the background.
#[derive(Clone, Copy)]
pub(crate) struct Stands {
    pub(crate) on_a_turn: bool,
    pub(crate) in_the_background: bool,
}

impl Stands {
    fn is_idle(self) -> bool {
        !self.on_a_turn && !self.in_the_background
    }
}

pub(crate) struct Running {
    pub(crate) claims: Capabilities,
    pub(crate) stands: Stands,
}

impl Running {
    /// Connecting can end its calls to a server it's connected to, and it takes nothing the person sends meanwhile, so
    /// a turn isn't cut into.
    pub(super) fn is_asked_now(&self) -> bool {
        !self.stands.on_a_turn
    }

    /// `None` where it can't be given one at all.
    fn takes_a_set_now(&self) -> Option<bool> {
        let taken = self.claims.setup.tool_server_changes?.taken;
        match taken {
            Taken::AtOnce => Some(true),
            Taken::BetweenTurns => Some(!self.stands.on_a_turn),
            Taken::WhenIdle => Some(self.stands.is_idle()),
            Taken::Unknown => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Looked {
    /// Those it hasn't had as they are, and has, or is to connect to now.
    had: Vec<Had>,
    /// Those it's to connect to once its turn ends, which is what clients are told of each.
    waiting: Vec<ToolServerId>,
    /// The hub's servers to give it now, in the place of those it has.
    set: Option<BTreeSet<ToolServerId>>,
}

/// What's to be asked of the run now.
#[derive(Default)]
pub(crate) struct Asks {
    pub(crate) reconnects: Vec<(ToolServerId, ToolServerState)>,
    pub(crate) set: Option<BTreeSet<ToolServerId>>,
}

struct Had {
    id: ToolServerId,
    now: ServerAsSent,
    by_connecting: Option<ToolServerState>,
}

impl Looked {
    /// Whether [`Self::mark`] would change anything.
    pub(crate) fn marks(&self, said: &[ToolServerState]) -> bool {
        said.iter().any(|said| said.connects_again != self.waits(said))
    }

    pub(crate) fn mark(&self, said: &mut [ToolServerState]) {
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
    /// Of a run launched with `had`.
    pub(crate) fn launched(run: RunId, had: ServersAsSent) -> Self {
        Self { run, given: Some(had.ids()), had, giving: None }
    }

    /// Of a run nothing says the servers of.
    pub(crate) fn not_known(run: RunId) -> Self {
        Self { run, had: ServersAsSent::default(), given: None, giving: None }
    }

    pub(crate) fn is_of(&self, run: RunId) -> bool {
        self.run == run
    }

    pub(crate) fn look(&self, now: &ServersAsSent, said: &[ToolServerState], running: &Running) -> Looked {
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
        looked.set = self.set_due(now, running);
        looked
    }

    /// A set is due when the hub's servers aren't those it was given, and it can take one now. One it's being given
    /// isn't given again.
    fn set_due(&self, now: &ServersAsSent, running: &Running) -> Option<BTreeSet<ToolServerId>> {
        let given = self.given.as_ref()?;
        let ids = now.ids();
        let due = ids != *given && self.giving.as_ref() != Some(&ids);
        (due && running.takes_a_set_now()?).then_some(ids)
    }

    /// What it's to connect to counts as had only once the ask reaches the agent, whatever connecting comes to, so each
    /// is asked for until an ask does.
    pub(crate) fn take(&mut self, looked: Looked) -> Asks {
        let mut due = Asks::default();
        for Had { id, now, by_connecting } in looked.had {
            match by_connecting {
                Some(server) => due.reconnects.push((id, server)),
                None => self.had.set(id, now),
            }
        }
        self.giving.clone_from(&looked.set);
        due.set = looked.set;
        due
    }

    pub(crate) fn has_had(&mut self, id: &ToolServerId, now: ServerAsSent) {
        self.had.set(id.clone(), now);
    }

    /// Once its worker answers a set. One the agent took is what it was given, and each server in it is had as it was
    /// when the set was sent, so one added isn't connected to again for being new.
    pub(crate) fn given(&mut self, ids: &BTreeSet<ToolServerId>, now: Option<&ServersAsSent>) {
        if self.giving.as_ref() == Some(ids) {
            self.giving = None;
        }
        let Some(now) = now else { return };
        for id in ids {
            if let Some(server) = now.of(id) {
                self.had.set(id.clone(), server.clone());
            }
        }
        self.given = Some(ids.clone());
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
