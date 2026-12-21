use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::Claimed;
use super::area::area;
pub use super::catalog::{ServerTool, ToolInput};
pub use super::server_icon::ServerIcon;
use crate::model::{ToolServerId, ids};

area! { "the agent's setup";
    /// Roundhouse's instructions reach the agent's system prompt at every launch, a resumed one included, and each of
    /// its subagents' too.
    Instructions => 1 instructions: Claimed,
    /// The worker's tools reach the agent over MCP, with a token in a header of every request. The token is never where
    /// the agent's commands or git can read it, such as the worktree or a command's environment.
    ToolServer => 2 tool_server: Claimed,
    /// The instruction files the agent loaded are reported as it starts, and again as it loads more.
    InstructionFiles => 3 instruction_files: Claimed,
    /// The agent's tool servers are reported whole whenever it says one changed. The hub keeps the newest report as an
    /// observation of only that run. The worker identifies the servers it gave the agent, and can fill in
    /// descriptions and icons as it learns them from those servers.
    ToolServers => 4 tool_servers: Claimed,
    /// A tool server the agent isn't connected to can be connected to again as the agent runs. It's reported as
    /// starting, and then as what it comes to. One it's connected to is left as it is.
    ToolServerReconnect => 5 tool_server_reconnect: Claimed,
    /// A tool server the agent is connected to can be connected to again, and its tools listed again. It ends the calls
    /// to it that are running, and one that fails is lost until it's connected to again.
    ToolServerReload => 6 tool_server_reload: Claimed,
    /// The agent can be given the hub's tool servers again as it runs, with any added or removed since, when
    /// [`ToolServerChanges::taken`] says. Its report of them follows.
    ToolServerChanges => 7 tool_server_changes: ToolServerChanges,
    /// A tool server can be signed in to from a client: the page to open comes as the server's request, and the
    /// server's state says once it's done.
    ToolServerSignIn => 8 tool_server_sign_in: Claimed,
    /// The agent's hooks are reported as they run.
    Hooks => 9 hooks: Claimed,
    /// A one-off call answers a prompt with only the reply, on a cheap model, with no tools, instructions or hooks.
    OneOff => 10 one_off: Claimed,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolServerChanges {
    #[n(1)]
    pub taken: Taken,
}

/// When an agent can be given a changed list of tool servers without stopping anything it does.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Taken {
    /// Mid-turn too, as a call to another server goes on.
    #[n(1)]
    AtOnce,
    /// Once its turn has ended, since taking it would end the turn. Its background work goes on.
    #[n(2)]
    BetweenTurns,
    /// Once its turn has ended and nothing runs in the background, since taking it would end either.
    #[n(3)]
    WhenIdle,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

ids!(
    /// The name the agent has a tool server under.
    #[rrpc::message(transparent)]
    ServerName,
);

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ToolServerState {
    #[n(1)]
    pub name: ServerName,
    /// Which of the hub's servers it is, as the worker passed it at launch, so it's known after a rename, and apart
    /// from one set up in the CLI with the same name. `None` for one set up in the CLI, and from an adapter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub hubs: Option<ToolServerId>,
    #[n(3)]
    pub state: ServerState,
    /// On one line, without the secrets an agent's words can hold, such as a server's URL past its origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub tools: Option<u32>,
    /// When the agent expects to list this connection's tools. An absent list alone says nothing about when.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub lists_tools: Option<ListsTools>,
    /// Only the worker knows which built-in servers it gave the agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(7)]
    pub built_in: Option<BuiltInServer>,
    /// Empty when only a count is known. A CLI may report just the names.
    #[serde(default, skip_serializing_if = "<[ServerTool]>::is_empty")]
    #[n(8)]
    #[cbor(with = "shared")]
    pub catalog: Arc<[ServerTool]>,
    #[serde(default, skip_serializing_if = "<[ServerIcon]>::is_empty")]
    #[n(9)]
    #[cbor(with = "shared")]
    pub icons: Arc<[ServerIcon]>,
    /// When the agent is to have one of the hub's servers as it is, after the person signed in to it or edited it.
    /// Only the hub says it. `None` where the agent has it, and where nothing says when, such as while it's
    /// connecting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(10)]
    pub connects_again: Option<ConnectsAgain>,
}

mod shared {
    use std::sync::Arc;

    use rrpc::minicbor::{Decode, Decoder, Encode, Encoder, decode as input, encode as output};

    pub(super) fn encode<T: Encode<C>, C, W: output::Write>(
        values: &[T],
        encoder: &mut Encoder<W>,
        ctx: &mut C,
    ) -> Result<(), output::Error<W::Error>> {
        values.encode(encoder, ctx)
    }

    pub(super) fn decode<'a, T: Decode<'a, C>, C>(
        decoder: &mut Decoder<'a>,
        ctx: &mut C,
    ) -> Result<Arc<[T]>, input::Error> {
        Vec::<T>::decode(decoder, ctx).map(Into::into)
    }
}

impl ToolServerState {
    pub fn new(name: ServerName, state: ServerState) -> Self {
        Self {
            name,
            state,
            hubs: None,
            error: None,
            tools: None,
            lists_tools: None,
            built_in: None,
            catalog: Arc::default(),
            icons: Arc::default(),
            connects_again: None,
        }
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum BuiltInServer {
    #[n(1)]
    Roundhouse,
    #[n(2)]
    Browser,
    #[n(3)]
    Computer,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ListsTools {
    /// At the start of the agent's next turn.
    #[n(1)]
    NextTurn,
    #[serde(other)]
    #[n(2)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConnectsAgain {
    /// When the hub asks it to.
    #[n(1)]
    WhenItsTurnEnds,
    #[serde(other)]
    #[n(2)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ServerState {
    #[n(1)]
    Starting,
    #[n(2)]
    Connected,
    #[n(3)]
    NeedsSignIn,
    #[n(4)]
    Failed,
    #[n(5)]
    Disabled,
    /// The agent has said nothing of it, or something this build doesn't know.
    #[serde(other)]
    #[n(6)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HookRun {
    /// In the agent's words, such as `PreToolUse`.
    pub event: String,
    pub outcome: HookOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HookOutcome {
    Passed,
    /// It stopped what it ran for, such as a tool's use or the turn's end.
    Blocked,
    Failed,
    #[serde(other)]
    Unknown,
}
