use protocol::capability::approvals::Decision;
use protocol::capability::asking::QuestionAnswer;
use protocol::capability::calls::call::Patch;
use protocol::capability::setup::ServerName;
use protocol::event::EventBody;
use protocol::model::{SubagentId, UseChoice};
use serde_json::{Map, Value};

use super::super::Approval;
use crate::calls::{EditFile, Recorded, ToolCall, WriteFile, typed};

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
    Edit(EditFile<'a>),
    Write(WriteFile<'a>),
    Patch(&'a Patch),
    /// All that a tool with no kind was given, as JSON over several lines.
    Input(String),
    /// The input that matters most to any other tool, on one line, such as a URL.
    MainInput(String),
}

impl Given<'_> {
    pub fn path(&self) -> Option<&str> {
        match self {
            Given::Edit(EditFile { path, .. }) | Given::Write(WriteFile { path, .. }) => Some(path),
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
    pub fn of(body: &'a EventBody) -> Option<Self> {
        let EventBody::ApprovalRequested { asked_by, request, .. } = body else { return None };
        let recorded = Recorded::asked(body)?;
        let Recorded::Typed(typed) = recorded;
        let call = ToolCall::read(recorded);
        let summary = call.summary();
        let tool = typed::title(typed);
        let (tool, about, given) = match call {
            ToolCall::Command(command) => (tool, command.described(), Some(Given::Command(command.command))),
            ToolCall::Edit(edit) => (tool, None, Some(Given::Edit(edit))),
            ToolCall::Write(write) => (tool, None, Some(Given::Write(write))),
            ToolCall::Patch(patch) => (tool, None, Some(Given::Patch(patch))),
            // Asked about by its typed input, which holds what it puts in the cell.
            ToolCall::NotebookEdit(_) => (tool, None, Some(Given::MainInput(typed::input(typed)))),
            ToolCall::Other(other) => {
                let given = gives_something(recorded.input()).then(|| Given::Input(typed::input(typed)));
                (other.name().to_string(), None, given)
            }
            ToolCall::Browser(browser) => {
                let given = gives_something(recorded.input()).then(|| Given::Input(typed::input(typed)));
                (browser.doing(), None, given)
            }
            ToolCall::Read(_)
            | ToolCall::Search(_)
            | ToolCall::Agent(_)
            | ToolCall::ToSubagents(_)
            | ToolCall::MakeImage(_)
            | ToolCall::Typed(_)
            | ToolCall::Fetch(_)
            | ToolCall::WebSearch(_)
            | ToolCall::Advisor => (tool, None, summary.map(Given::MainInput)),
        };
        let about = about.map(str::trim).filter(|about| !about.is_empty());
        let (server, reason) = (recorded.server(), request.why.as_deref());
        Some(Self { tool, server, about, given, reason, asked_by: asked_by.as_ref() })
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
