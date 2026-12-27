use std::borrow::Cow;
use std::fmt::Write as _;

use protocol::capability::calls::call::{CellEdit, FilePatch, NotebookEdit, Patch, PatchChange};
use protocol::capability::calls::output::{FileOutcome, Found};
use protocol::capability::calls::{Call, CallKind, CallOutput};
use protocol::capability::setup::ServerName;
use serde_json::Value;

use super::command::{Presentation, presentation};
use super::{Browser, Looks, Other, RemoteCommand, agent, count, first_line, other, plain, subagents, web};

pub fn server(call: &Call) -> Option<&ServerName> {
    let Call::Mcp { server, .. } = call else { return None };
    Some(server)
}

pub fn raw_input(call: &Call) -> &Value {
    if let Call::Mcp { input, .. } | Call::Other { input, .. } = call { input } else { &Value::Null }
}

/// `None` when grouping would hide a description. Background commands and commands with
/// output in passages keep their command presentation even for reads and searches.
pub fn group_kind(call: &Call, background: bool, chunked: bool) -> Option<CallKind> {
    if let Call::Command(command) = call {
        return match presentation(command, background, chunked) {
            Presentation::Read(_) => Some(CallKind::Read),
            Presentation::Search { .. } => Some(CallKind::Search),
            Presentation::Command => command.described().is_none().then_some(CallKind::Command),
        };
    }
    if RemoteCommand::of::<()>(call, None).is_some() {
        return None;
    }
    let description = if let Call::Subagent(start) = call {
        agent::description(start)
    } else if let Call::Monitor(monitor) = call {
        plain::monitor_description(monitor)
    } else if let Call::Mcp { input, .. } | Call::Other { input, .. } = call {
        super::description(input).filter(|_| Browser::of(call).is_none())
    } else {
        None
    };
    description.is_none().then(|| call.kind())
}

/// The chat draws some kinds with their own titles that say more, such as how many lines a read read.
pub fn title(call: &Call) -> String {
    let words = match call {
        Call::Command(_) => "Command",
        Call::WriteInput(input) => plain::write_input_title(input),
        Call::Read(_) => "Read",
        Call::Write(_) => "Write",
        Call::Edit(_) | Call::Patch(_) => "Edit",
        Call::NotebookEdit(edit) => notebook_title(edit),
        Call::Search(_) => Looks::InFiles.title(),
        Call::FindFiles(_) => Looks::ForNames.title(),
        Call::Fetch(_) => web::FETCH,
        Call::WebSearch(_) => web::SEARCH,
        Call::FindInPage(_) => "Find in a page",
        Call::Todos(_) => "Update the todo list",
        Call::Subagent(_) => "Subagent",
        Call::MessageSubagent(_) => "Message a subagent",
        Call::WaitForSubagents(wait) => match wait.subagents.len() {
            0 => "Wait for any subagent",
            1 => "Wait for a subagent",
            _ => "Wait for subagents",
        },
        Call::StopSubagent(_) => "Stop a subagent",
        Call::ViewImage(_) => "View an image",
        Call::GenerateImage(_) => "Make an image",
        Call::Skill(_) => "Use a skill",
        Call::Lsp(lsp) => plain::lsp_title(lsp),
        Call::Advisor => "Ask the advisor",
        Call::Sleep(_) => "Wait",
        Call::Monitor(_) => "Monitor",
        Call::Schedule(_) => "Schedule a prompt",
        Call::Workflow(_) => "Run a workflow",
        Call::Questions => "Ask questions",
        Call::Plan => "Ask to approve a plan",
        Call::Mcp { tool, .. } | Call::Other { tool, .. } => return tool.clone(),
        Call::Unknown => other::UNKNOWN_TOOL,
    };
    words.into()
}

pub fn summary(call: &Call) -> Option<String> {
    let about = match call {
        Call::WriteInput(input) => return nonempty(input.text.as_str()),
        Call::FindInPage(find) => return nonempty(find.pattern.as_str()),
        Call::Todos(list) => return Some(count(list.items.len(), "todo", "todos")),
        Call::Skill(skill) => return nonempty(skill.name.as_str()),
        Call::Lsp(lsp) => return Some(plain::lsp_place(lsp)),
        Call::Sleep(sleep) => return Some(plain::how_long(*sleep)),
        Call::Monitor(monitor) => return Some(plain::watching(monitor)),
        Call::Schedule(schedule) => return nonempty(schedule.prompt.as_str()),
        Call::Workflow(workflow) => return workflow.name.as_deref().and_then(nonempty),
        Call::Advisor | Call::Questions | Call::Plan | Call::Unknown => None,
        Call::Command(command) => Some(command.command.as_str()),
        Call::Read(file) => Some(file.path.as_str()),
        Call::ViewImage(view) => Some(view.path.as_str()),
        Call::Write(file) => Some(file.path.as_str()),
        Call::Edit(file) => Some(file.path.as_str()),
        Call::Patch(patch) => return Some(paths(patch)),
        Call::NotebookEdit(edit) => Some(edit.path.as_str()),
        Call::Search(search) => Some(search.pattern.as_str()),
        Call::FindFiles(find) => Some(find.pattern.as_str()),
        Call::Fetch(fetch) => Some(fetch.url.as_str()),
        Call::WebSearch(search) => Some(search.query.as_str()),
        Call::GenerateImage(image) => return nonempty(&image.prompt),
        Call::Subagent(start) => agent::description(start).or_else(|| agent::prompt(start)),
        Call::MessageSubagent(to) => Some(to.message.as_str()),
        Call::WaitForSubagents(wait) => return subagents::waiting_for(wait),
        Call::StopSubagent(stop) => Some(stop.subagent.as_str()),
        Call::Mcp { .. } if let Some(browser) = Browser::of(call) => return Some(browser.doing()),
        Call::Mcp { tool, input, .. } | Call::Other { tool, input } => return Other::typed(tool, input).summary,
    };
    about.map(|text| first_line(text).to_string())
}

fn nonempty(text: &str) -> Option<String> {
    Some(first_line(text)).filter(|s| !s.is_empty()).map(str::to_string)
}

pub fn notebook_title(edit: &NotebookEdit) -> &'static str {
    match edit.does {
        CellEdit::Replace => "Edit a cell",
        CellEdit::InsertAfter => "Add a cell",
        CellEdit::Delete => "Delete a cell",
        CellEdit::Unknown => "Edit a notebook",
    }
}

/// `None` until what came back says what the patch changed.
pub fn outcome<'a>(file: &FilePatch, output: Option<&'a CallOutput>) -> Option<&'a FileOutcome> {
    let Some(CallOutput::Changed { files }) = output else { return None };
    files.iter().find(|outcome| outcome.path == file.path)
}

fn paths(patch: &Patch) -> String {
    patch.files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>().join(", ")
}

/// The call's own input, without inventing another agent's tool shape.
pub fn input(call: &Call) -> String {
    if let Call::Patch(patch) = call {
        return patch_input(patch);
    }
    match call {
        Call::Mcp { input, .. } | Call::Other { input, .. } => serde_json::to_string_pretty(input).unwrap_or_default(),
        Call::Command(_)
        | Call::WriteInput(_)
        | Call::Read(_)
        | Call::Write(_)
        | Call::Edit(_)
        | Call::Patch(_)
        | Call::NotebookEdit(_)
        | Call::Search(_)
        | Call::FindFiles(_)
        | Call::Fetch(_)
        | Call::WebSearch(_)
        | Call::FindInPage(_)
        | Call::Todos(_)
        | Call::Subagent(_)
        | Call::MessageSubagent(_)
        | Call::WaitForSubagents(_)
        | Call::StopSubagent(_)
        | Call::ViewImage(_)
        | Call::GenerateImage(_)
        | Call::Skill(_)
        | Call::Lsp(_)
        | Call::Advisor
        | Call::Sleep(_)
        | Call::Monitor(_)
        | Call::Schedule(_)
        | Call::Workflow(_)
        | Call::Questions
        | Call::Plan
        | Call::Unknown => serde_json::to_string_pretty(call).unwrap_or_default(),
    }
}

fn patch_input(patch: &Patch) -> String {
    patch
        .files
        .iter()
        .map(|file| {
            let body = match &file.change {
                PatchChange::Add { content } => content.lines().fold(String::new(), |mut text, line| {
                    let _ = writeln!(text, "+{line}");
                    text
                }),
                PatchChange::Delete => "Deleted\n".into(),
                PatchChange::Update { move_to, hunks } => {
                    let mut text = move_to.as_ref().map_or_else(String::new, |path| format!("Moved to {path}\n"));
                    for hunk in hunks {
                        let _ = writeln!(text, "@@ {}", hunk.after.as_deref().unwrap_or(""));
                        for line in &hunk.lines {
                            let mark = match line.mark {
                                protocol::event::LineMark::Added => '+',
                                protocol::event::LineMark::Removed => '-',
                                protocol::event::LineMark::Same | protocol::event::LineMark::Unknown => ' ',
                            };
                            let _ = writeln!(text, "{mark}{}", line.text);
                        }
                    }
                    text
                }
                PatchChange::Unknown => "Unknown change\n".into(),
            };
            format!("{}\n{body}", file.path)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn output(output: &CallOutput) -> String {
    text(output).into_owned()
}

pub(super) fn text(output: &CallOutput) -> Cow<'_, str> {
    Cow::Owned(match output {
        CallOutput::Command(command) => return Cow::Borrowed(&command.output),
        CallOutput::Words { text } | CallOutput::Page { text, .. } => return Cow::Borrowed(text),
        CallOutput::Report { report } => return Cow::Borrowed(report),
        CallOutput::Lines(lines) => lines.lines.join("\n"),
        CallOutput::Paths(paths) => paths.paths.join("\n"),
        CallOutput::Changed { files } => files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>().join("\n"),
        // A summary is said as the call's line, not again under it.
        CallOutput::Mcp { content, structured, summary: _ } => super::mcp::plain(content, structured.as_ref()),
        // An image says what it was made from, if it's one the agent made.
        CallOutput::Image { prompt, .. } => return Cow::Borrowed(prompt.as_deref().unwrap_or_default()),
        CallOutput::Encrypted | CallOutput::Backgrounded { .. } => String::new(),
        CallOutput::Document { pages } => {
            pages.map_or_else(|| "Document".into(), |n| format!("{} pages", written_counts::whole(n)))
        }
        CallOutput::Unknown => "Unknown tool output".into(),
        CallOutput::Found(found) => found_text(found),
        CallOutput::WebResults { results, summary } => {
            let links = results.iter().map(|result| format!("{} ({})", result.title, result.url));
            let links = links.collect::<Vec<_>>().join("\n");
            [links.as_str(), summary.as_deref().unwrap_or_default()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n")
        }
    })
}

/// As ripgrep prints a search.
fn found_text(found: &Found) -> String {
    match found {
        Found::Lines { lines, .. } => {
            lines.iter().map(|line| format!("{}:{}:{}", line.path, line.line, line.text)).collect::<Vec<_>>().join("\n")
        }
        Found::Files(paths) => paths.paths.join("\n"),
        Found::Count { matches, files } => super::Found::Count { matches: *matches, files: *files }.summary(),
        Found::Unknown => "Unknown search result".into(),
    }
}

pub fn image_prompt<'a>(
    made: &'a protocol::capability::calls::call::GenerateImage,
    output: Option<&'a CallOutput>,
) -> Option<&'a str> {
    let returned = output.and_then(|output| {
        let CallOutput::Image { prompt, .. } = output else { return None };
        prompt.as_deref()
    });
    returned.or(Some(made.prompt.as_str())).filter(|asked| !asked.trim().is_empty())
}
