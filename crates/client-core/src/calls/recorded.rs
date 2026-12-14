use agent::Agent;
use browser::Browser;
use command::Command;
use files::{EditFile, ReadFile, WriteFile};
use other::Other;
use protocol::capability::approvals::Asks;
use protocol::capability::calls::Call;
use protocol::capability::calls::call::{GenerateImage, NotebookEdit, Patch};
use protocol::capability::setup::ServerName;
use protocol::event::{ContentBlock, EventBody};
use search::Search;
use serde_json::Value;
use subagents::ToSubagents;
use web::{Fetch, WebSearch};

use super::{agent, browser, command, files, other, search, subagents, web};

pub enum ToolCall<'a> {
    Command(Command<'a>),
    Read(ReadFile<'a>),
    Write(WriteFile<'a>),
    Edit(EditFile<'a>),
    Search(Search<'a>),
    Agent(Agent<'a>),
    ToSubagents(ToSubagents<'a>),
    Fetch(Fetch<'a>),
    WebSearch(WebSearch<'a>),
    /// A call of the hub's browser, which says what it did once it answered.
    Browser(Browser<'a>),
    Advisor,
    Patch(&'a Patch),
    NotebookEdit(&'a NotebookEdit),
    /// Codex says what it made only in what came back.
    MakeImage(&'a GenerateImage),
    Other(Other),
    Typed(&'a protocol::capability::calls::Call),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatAction {
    Message,
    Follow,
    Unfollow,
}

impl ChatAction {
    pub fn title(self) -> &'static str {
        match self {
            Self::Message => "Message",
            Self::Follow => "Following",
            Self::Unfollow => "Stopped following",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Recorded<'a> {
    Typed(&'a Call),
}

impl<'a> Recorded<'a> {
    pub fn of(block: &'a ContentBlock) -> Option<Self> {
        let ContentBlock::Call { call, .. } = block else { return None };
        Some(Self::Typed(call))
    }

    pub fn asked(body: &'a EventBody) -> Option<Self> {
        let EventBody::ApprovalRequested { request, .. } = body else { return None };
        match &request.asks {
            Asks::Call { call } => Some(Self::Typed(call)),
            Asks::Questions { .. }
            | Asks::Plan { .. }
            | Asks::Network { .. }
            | Asks::Access { .. }
            | Asks::Server(_)
            | Asks::Unknown => None,
        }
    }

    /// A stop names the follow by ID. Its successful answer identifies the chat even after
    /// the live follow has gone away.
    pub fn chat_action(&self, answer: Option<&str>) -> Option<(protocol::model::SessionId, ChatAction)> {
        let Self::Typed(Call::Mcp { server, tool, input }) = *self else { return None };
        if server.as_str() != protocol::worker::TOOLS_SERVER {
            return None;
        }
        let result;
        let (record, action) = match tool.as_str() {
            "prompt_chat" => (input, ChatAction::Message),
            "follow_chat" => (input, ChatAction::Follow),
            "stop_following" => {
                result = serde_json::from_str(answer?).ok()?;
                (&result, ChatAction::Unfollow)
            }
            _ => return None,
        };
        let protocol::link::Link::Session(chat) = record.get("chat")?.as_str()?.parse().ok()? else { return None };
        Some((chat, action))
    }

    pub fn hands_off(&self) -> bool {
        matches!(self, Self::Typed(Call::Subagent(_)))
    }

    /// Its request for approval carries the questions or plan in full, so a client draws that rather than the call.
    pub fn asks_the_person(&self) -> bool {
        matches!(self, Self::Typed(Call::Questions | Call::Plan))
    }

    /// The tray above the composer shows these, rather than the transcript.
    pub fn updates_todos(&self) -> bool {
        matches!(self, Self::Typed(Call::Todos(_)))
    }

    /// `null` for a call of a kind, whose input is typed.
    pub fn input(&self) -> &'a Value {
        match *self {
            Self::Typed(Call::Mcp { input, .. } | Call::Other { input, .. }) => input,
            Self::Typed(_) => &Value::Null,
        }
    }

    /// As its agent calls it, which [`crate::tool_servers::ToolServerNames`] says how to show.
    pub fn server(&self) -> Option<&'a ServerName> {
        match *self {
            Self::Typed(Call::Mcp { server, .. }) => Some(server),
            Self::Typed(_) => None,
        }
    }

    pub fn summary(&self) -> Option<String> {
        ToolCall::read(*self).summary()
    }
}

impl<'a> ToolCall<'a> {
    pub fn read(call: Recorded<'a>) -> Self {
        match call {
            Recorded::Typed(call) => super::typed::read(call),
        }
    }

    /// The same wherever the call is shown, such as in an approval. `None` for a call with nothing to say, such as
    /// the advisor.
    pub fn summary(&self) -> Option<String> {
        let about = match self {
            ToolCall::Command(command) => command.summary(),
            ToolCall::Read(ReadFile { path, .. })
            | ToolCall::Write(WriteFile { path, .. })
            | ToolCall::Edit(EditFile { path, .. }) => path,
            ToolCall::Search(search) => search.pattern,
            ToolCall::Agent(agent) => agent.described().or(agent.prompt)?,
            ToolCall::ToSubagents(to) => return to.summary(),
            ToolCall::Fetch(fetch) => fetch.url,
            ToolCall::WebSearch(search) => search.query,
            ToolCall::Browser(browser) => return Some(browser.doing()),
            ToolCall::Advisor => return None,
            ToolCall::Patch(patch) => return Some(super::typed::paths(patch)),
            ToolCall::NotebookEdit(edit) => &edit.path,
            ToolCall::MakeImage(made) => {
                return Some(first_line(&made.prompt)).filter(|about| !about.is_empty()).map(str::to_string);
            }
            ToolCall::Other(other) => return other.summary.clone(),
            ToolCall::Typed(call) => return super::typed::summary(call),
        };
        Some(first_line(about).to_string())
    }
}

/// Inputs that usually say what a call is about, in the order they're looked for.
const MAIN_INPUTS: &[&str] = &["command", "file_path", "path", "pattern", "url", "query", "prompt"];

pub(super) fn main_input(input: &Value) -> Option<&str> {
    MAIN_INPUTS.iter().find_map(|key| str_field(input, key)).map(first_line)
}

pub(super) fn description(input: &Value) -> Option<&str> {
    str_field(input, "description").map(str::trim).filter(|d| !d.is_empty())
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{} {many}", written_counts::whole(n)) }
}

pub fn first_line(text: &str) -> &str {
    text.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim()
}

pub(super) fn str_field<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str)
}
