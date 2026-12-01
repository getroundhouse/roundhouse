use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    Command, Edit, Fetch, FindFiles, FindInPage, GenerateImage, Lsp, MessageSubagent, Monitor, NotebookEdit, Patch,
    Read, Schedule, Search, Sleep, StartSubagent, StopSubagent, UseSkill, ViewImage, WaitForSubagents, WebSearch,
    Workflow, Write, WriteInput,
};
use crate::capability::calls::CallKind;
use crate::capability::output::TodoList;
use crate::capability::setup::ServerName;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Call {
    Command(Command),
    /// Writing to a command that's still running in a terminal.
    WriteInput(WriteInput),
    Read(Read),
    Write(Write),
    Edit(Edit),
    /// Changing several files at once, each added, removed, changed or moved.
    Patch(Patch),
    NotebookEdit(NotebookEdit),
    Search(Search),
    FindFiles(FindFiles),
    Fetch(Fetch),
    WebSearch(WebSearch),
    FindInPage(FindInPage),
    Todos(TodoList),
    Subagent(StartSubagent),
    MessageSubagent(MessageSubagent),
    WaitForSubagents(WaitForSubagents),
    StopSubagent(StopSubagent),
    ViewImage(ViewImage),
    GenerateImage(GenerateImage),
    Skill(UseSkill),
    Lsp(Lsp),
    /// Asking a stronger model that reads the whole conversation and advises the agent. It takes no input.
    Advisor,
    Sleep(Sleep),
    /// Watching a command's output in the background, and waking the agent each time it prints.
    Monitor(Monitor),
    Schedule(Schedule),
    Workflow(Workflow),
    /// The questions are in its request for approval.
    Questions,
    /// The plan is in its request for approval.
    Plan,
    Mcp {
        server: ServerName,
        tool: String,
        input: Value,
    },
    /// `tool` is the agent's name for it, or its title when the agent sends no separate tool name, as generic ACP does.
    Other {
        tool: String,
        input: Value,
    },
    #[serde(other)]
    Unknown,
}

impl Call {
    pub fn kind(&self) -> CallKind {
        match self {
            Call::Command(_) => CallKind::Command,
            Call::WriteInput(_) => CallKind::WriteInput,
            Call::Read(_) => CallKind::Read,
            Call::Write(_) => CallKind::Write,
            Call::Edit(_) => CallKind::Edit,
            Call::Patch(_) => CallKind::Patch,
            Call::NotebookEdit(_) => CallKind::NotebookEdit,
            Call::Search(_) => CallKind::Search,
            Call::FindFiles(_) => CallKind::FindFiles,
            Call::Fetch(_) => CallKind::Fetch,
            Call::WebSearch(_) => CallKind::WebSearch,
            Call::FindInPage(_) => CallKind::FindInPage,
            Call::Todos(_) => CallKind::Todos,
            Call::Subagent(_) => CallKind::Subagent,
            Call::MessageSubagent(_) => CallKind::MessageSubagent,
            Call::WaitForSubagents(_) => CallKind::WaitForSubagents,
            Call::StopSubagent(_) => CallKind::StopSubagent,
            Call::ViewImage(_) => CallKind::ViewImage,
            Call::GenerateImage(_) => CallKind::GenerateImage,
            Call::Skill(_) => CallKind::Skill,
            Call::Lsp(_) => CallKind::Lsp,
            Call::Advisor => CallKind::Advisor,
            Call::Sleep(_) => CallKind::Sleep,
            Call::Monitor(_) => CallKind::Monitor,
            Call::Schedule(_) => CallKind::Schedule,
            Call::Workflow(_) => CallKind::Workflow,
            Call::Questions => CallKind::Questions,
            Call::Plan => CallKind::Plan,
            Call::Mcp { .. } => CallKind::Mcp,
            Call::Other { .. } => CallKind::Other,
            Call::Unknown => CallKind::Unknown,
        }
    }
}
