use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::QuestionAnswer;
use protocol::capability::calls::Call;
use protocol::capability::calls::call::{Edit, Patch, Write};
use protocol::capability::setup::ServerName;
use protocol::client::reader::Body;
use protocol::model::{SubagentId, UseChoice};
use serde_json::{Map, Value};
use transcript::calls::{Browser, tool_name, typed};

use super::super::Approval;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolUseAsked<'a> {
    /// A name to show: the agent's name for one of its tools, and a readable one for any other.
    pub tool: String,
    /// As its agent calls it, which [`crate::tool_servers::ToolServerNames`] says how to show. `None` for a tool from
    /// none.
    pub server: Option<&'a ServerName>,
    /// For a command, the agent's own line about it. Where it's `None`, what the tool was given says it.
    pub about: Option<&'a str>,
    pub given: Option<Given<'a>>,
    pub reason: Option<&'a str>,
    /// `None` for the agent itself.
    pub asked_by: Option<&'a SubagentId>,
}

/// What a tool was given, which is what allowing its use allows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Given<'a> {
    Command(&'a str),
    Edit(&'a Edit),
    Write(&'a Write),
    Patch(&'a Patch),
    /// All that a tool with no kind was given, as JSON over several lines.
    Input(String),
    /// The input that matters most to any other tool, on one line, such as a URL.
    MainInput(String),
}

impl Given<'_> {
    pub fn path(&self) -> Option<&str> {
        match self {
            Given::Edit(Edit { path, .. }) | Given::Write(Write { path, .. }) => Some(path),
            Given::Patch(Patch { files }) => match files.as_slice() {
                [file] => Some(&file.path),
                _ => None,
            },
            Given::Command(_) | Given::Input(_) | Given::MainInput(_) => None,
        }
    }
}

/// The answers to a tool's use, in the order every client shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolUseAnswer {
    Allow,
    Deny,
}

impl ToolUseAnswer {
    pub const ALL: [ToolUseAnswer; 2] = [ToolUseAnswer::Allow, ToolUseAnswer::Deny];

    pub fn at(place: usize) -> Option<Self> {
        Self::ALL.get(place).copied()
    }

    pub fn place(self) -> usize {
        match self {
            ToolUseAnswer::Allow => 0,
            ToolUseAnswer::Deny => 1,
        }
    }

    pub fn chosen(self) -> UseChoice {
        match self {
            ToolUseAnswer::Allow => UseChoice::Allow,
            ToolUseAnswer::Deny => UseChoice::Deny,
        }
    }

    pub fn of(chosen: UseChoice) -> Option<Self> {
        match chosen {
            UseChoice::Allow => Some(ToolUseAnswer::Allow),
            UseChoice::Deny => Some(ToolUseAnswer::Deny),
            UseChoice::Unknown => None,
        }
    }
}

impl<'a> ToolUseAsked<'a> {
    pub fn of_item(body: &'a Body) -> Option<Self> {
        let Body::ApprovalRequested { asked_by, request, .. } = body else { return None };
        let asked_by = asked_by.as_ref();
        let Asks::Call { call } = &request.asks else { return None };
        let mut tool = typed::title(call);
        let mut about = None;
        let given = match call {
            Call::Command(command) => {
                about = command.described();
                Some(Given::Command(&command.command))
            }
            Call::Edit(edit) => Some(Given::Edit(edit)),
            Call::Write(write) => Some(Given::Write(write)),
            Call::Patch(patch) => Some(Given::Patch(patch)),
            Call::NotebookEdit(_) => Some(Given::MainInput(typed::input(call))),
            Call::Mcp { tool: name, input, .. } | Call::Other { tool: name, input } => {
                tool = Browser::of(call).map_or_else(|| tool_name(name), |browser| browser.doing());
                gives_something(input).then(|| Given::Input(typed::input(call)))
            }
            Call::Read(_)
            | Call::Search(_)
            | Call::Subagent(_)
            | Call::MessageSubagent(_)
            | Call::WaitForSubagents(_)
            | Call::StopSubagent(_)
            | Call::GenerateImage(_)
            | Call::ViewImage(_)
            | Call::Fetch(_)
            | Call::WebSearch(_)
            | Call::Advisor
            | Call::FindFiles(_)
            | Call::WriteInput(_)
            | Call::FindInPage(_)
            | Call::Skill(_)
            | Call::Lsp(_)
            | Call::Sleep(_)
            | Call::Monitor(_)
            | Call::Schedule(_)
            | Call::Workflow(_)
            | Call::Todos(_)
            | Call::Questions
            | Call::Plan
            | Call::Unknown => typed::summary(call).map(Given::MainInput),
        };
        let (server, reason) = (typed::server(call), request.why.as_deref());
        Some(Self { tool, server, about, given, reason, asked_by })
    }
}

fn gives_something(input: &Value) -> bool {
    !input.is_null() && !input.as_object().is_some_and(Map::is_empty)
}

impl Approval<'_> {
    /// What's typed denies the use in those words, whatever's chosen with it. Otherwise the one answer chosen decides,
    /// by its place in [`ToolUseAnswer::ALL`], and `None` for none or several.
    pub fn deciding_tool_use(&self, answer: &QuestionAnswer) -> Option<Decision> {
        if let Some(instead) = &answer.typed {
            return Some(self.refuse(Some(instead.clone())));
        }
        let [chosen] = answer.picked[..] else { return None };
        match ToolUseAnswer::at(usize::try_from(chosen).ok()?)? {
            ToolUseAnswer::Allow => self.approve(),
            ToolUseAnswer::Deny => Some(self.refuse(None)),
        }
    }
}
