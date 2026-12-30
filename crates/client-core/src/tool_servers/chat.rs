use std::sync::Arc;

use protocol::capability::setup::{BuiltInServer, ListsTools, ServerIcon, ServerName, ServerTool, ToolServerState};
use protocol::client::chat_controls::ChatControlState;
use protocol::model::ToolServerId;

use super::{Reload, ReloadRequest, SignIn, SignInFor, Stands};
use crate::records::Snapshot;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatToolServers {
    pub built_in: Vec<ChatToolServer>,
    /// Those the chat's project has, by the person's names for them, then any the agent has that the project no longer
    /// does.
    pub hubs: Vec<ChatToolServer>,
    pub own: OwnToolServers,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ChatServerId {
    BuiltIn(BuiltInServer),
    Saved(ToolServerId),
    Cli(ServerName),
}

/// What to show in an open tool list while the agent gets the tools again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitingForTools {
    Reconnecting,
    NextTurn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatToolServer {
    pub id: ChatServerId,
    pub catalog: Arc<[ServerTool]>,
    pub waiting_for_tools: Option<WaitingForTools>,
    pub icons: Arc<[ServerIcon]>,
    pub name: String,
    pub stands: Stands,
    pub reload: Option<Reload>,
}

impl ChatToolServer {
    /// Its name, how it stands and why, as they're read out.
    pub fn said(&self) -> String {
        let words = self.stands.words();
        let said = [Some(self.name.as_str()), words.as_deref(), self.stands.why()];
        let said: Vec<&str> = said.into_iter().flatten().collect();
        said.join(", ")
    }

    fn offers(&self) -> bool {
        !self.catalog.is_empty() || self.reload.is_some() || self.stands.sign_in_for().is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnToolServers {
    /// The agent says nothing of its servers, so they're never known.
    NeverSaid,
    /// The agent hasn't said yet, as before its first turn, and while it isn't running.
    NotKnown,
    /// By name, and none for a CLI with none.
    Listed(Vec<ChatToolServer>),
}

impl ChatToolServers {
    /// `None` where neither the hub nor the agent is known to have any. `sign_in` is this client's, whichever chat it
    /// was started in.
    pub fn of(
        records: &Snapshot,
        chat: &ChatControlState,
        sign_in: Option<&SignIn>,
        request: ReloadRequest,
    ) -> Option<Self> {
        let said = records.tool_servers_said(&chat.id);
        let row = |id, name: String, agents: Option<&ToolServerState>, stands: Stands| {
            let reload = Reload::of(chat, agents.map(|said| &said.name), &stands, request);
            let catalog = agents
                .filter(|_| {
                    matches!(
                        stands,
                        Stands::Connected | Stands::Tools(1..) | Stands::WhenItsTurnEnds { connected: true }
                    )
                })
                .map_or_else(Arc::default, |said| said.catalog.clone());
            let waiting_for_tools = if stands == Stands::Starting {
                Some(WaitingForTools::Reconnecting)
            } else if stands == Stands::Connected
                && catalog.is_empty()
                && agents.and_then(|server| server.lists_tools) == Some(ListsTools::NextTurn)
            {
                Some(WaitingForTools::NextTurn)
            } else {
                None
            };
            let icons = agents.map_or_else(Arc::default, |said| said.icons.clone());
            ChatToolServer { id, catalog, waiting_for_tools, icons, name, stands, reload }
        };
        let hubs = hubs(records, chat, said, sign_in, &row);
        let (built_in, own) = reported(records, chat, said, &row);
        let servers = Self { built_in, hubs, own };
        let own = matches!(&servers.own, OwnToolServers::Listed(own) if !own.is_empty());
        (own || !servers.hubs.is_empty() || !servers.built_in.is_empty()).then_some(servers)
    }

    pub fn needs_sign_in(&self) -> bool {
        self.hubs.iter().any(|server| server.stands.sign_in_for().is_some())
    }

    pub fn offers(&self) -> bool {
        self.each().any(ChatToolServer::offers)
    }

    pub fn each_said(&self) -> String {
        self.each().map(|server| format!("{}.", server.said())).collect::<Vec<_>>().join(" ")
    }

    pub fn server(&self, id: &ChatServerId) -> Option<&ChatToolServer> {
        self.each().find(|server| server.id == *id)
    }

    fn each(&self) -> impl Iterator<Item = &ChatToolServer> {
        let own = match &self.own {
            OwnToolServers::Listed(own) => own.as_slice(),
            OwnToolServers::NeverSaid | OwnToolServers::NotKnown => &[],
        };
        self.built_in.iter().chain(&self.hubs).chain(own)
    }

    /// What's read out for the plug, which says as much as its colour does: which servers need you to sign in, and
    /// which want more access.
    pub fn said(&self) -> String {
        let of = |wanted, one_does, several_do| {
            let needing = self.hubs.iter().filter(|server| server.stands.sign_in_for() == Some(wanted));
            let names: Vec<&str> = needing.map(|server| server.name.as_str()).collect();
            match names.as_slice() {
                [] => None,
                [one] => Some(format!("{one} {one_does}")),
                several => Some(format!("{} {several_do}", several.join(", "))),
            }
        };
        let needing = of(SignInFor::Use, "needs you to sign in", "need you to sign in");
        let wanting = of(SignInFor::MoreAccess, "wants more access", "want more access");
        let said: Vec<String> = [Some("MCP servers".to_string()), needing, wanting].into_iter().flatten().collect();
        said.join(", ")
    }
}

/// Makes a server's row of what it's called, how the agent says it is, if it does, and how it stands.
type Row<'a> = &'a dyn Fn(ChatServerId, String, Option<&ToolServerState>, Stands) -> ChatToolServer;

fn hubs(
    records: &Snapshot,
    chat: &ChatControlState,
    said: Option<&[ToolServerState]>,
    sign_in: Option<&SignIn>,
    row: Row,
) -> Vec<ChatToolServer> {
    let said_of = |id| said.into_iter().flatten().find(|server| server.hubs.as_ref() == Some(id));
    let held = records.tool_servers_of(chat).map(|server| {
        let agents = said_of(&server.id);
        row(
            ChatServerId::Saved(server.id.clone()),
            server.name.to_string(),
            agents,
            Stands::of_the_hubs(server, agents, said.is_some(), sign_in),
        )
    });
    let gone = said.into_iter().flatten().filter_map(|server| {
        let id = server.hubs.as_ref()?;
        // The person's name for it, unless that went with its record.
        let name = records.tool_server(id).map_or(server.name.as_str(), |held| held.name.as_str());
        let removed = || row(ChatServerId::Saved(id.clone()), name.to_string(), Some(server), Stands::Removed);
        (!records.tool_servers_of(chat).any(|held| held.id == *id)).then(removed)
    });
    held.chain(by_name(gone)).collect()
}

fn reported(
    records: &Snapshot,
    chat: &ChatControlState,
    said: Option<&[ToolServerState]>,
    row: Row,
) -> (Vec<ChatToolServer>, OwnToolServers) {
    let Some(said) = said else {
        let own = if says(records, chat) { OwnToolServers::NotKnown } else { OwnToolServers::NeverSaid };
        return (Vec::new(), own);
    };
    let mut built_in = Vec::new();
    let mut own = Vec::new();
    for server in said.iter().filter(|server| server.hubs.is_none()) {
        let (id, rows) = match server.built_in {
            Some(BuiltInServer::Unknown) | None => (ChatServerId::Cli(server.name.clone()), &mut own),
            Some(kind) => (ChatServerId::BuiltIn(kind), &mut built_in),
        };
        rows.push(row(id, server.name.to_string(), Some(server), Stands::of_the_clis(server)));
    }
    (by_name(built_in.into_iter()), OwnToolServers::Listed(by_name(own.into_iter())))
}

fn says(records: &Snapshot, chat: &ChatControlState) -> bool {
    let claims = match &chat.agent.capabilities {
        Some(run) => Some(run.claims.as_ref()),
        None => records.agents().of(chat.agent.selection.agent).map(|agent| &agent.capabilities),
    };
    claims.is_some_and(|claims| claims.setup.tool_servers.is_some())
}

fn by_name(servers: impl Iterator<Item = ChatToolServer>) -> Vec<ChatToolServer> {
    let mut servers: Vec<ChatToolServer> = servers.collect();
    servers.sort_by_cached_key(|server| server.name.to_lowercase());
    servers
}
