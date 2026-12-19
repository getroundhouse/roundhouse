use protocol::capability::calls::call::{
    Command, Edit, LineRange, MessageSubagent, Read, Replace, Replaces, Runs, Schedule, StartSubagent, StopSubagent,
    WebSearch, When, Workflow, Write,
};
use protocol::capability::calls::output::{CommandOutput, Ended, FileOutcome, Lines, McpContent};
use protocol::capability::calls::{Call, CallOutput};
use protocol::capability::output::{Todo, TodoList, TodoStatus};
use protocol::capability::setup::ServerName;
use protocol::event::FileChange;
use protocol::model::ModelName;
use serde_json::Value;

use super::envelope;
use crate::acp::{DiffWire, ToolCallWire, ToolKindWire, ToolStatusWire};
use crate::{browser_summary, file_change};

pub(super) fn translate_call(wire: &ToolCallWire) -> Call {
    let args = wire.args.as_ref().or(wire.raw_input.as_ref()).unwrap_or(&Value::Null);
    match wire.name.as_deref() {
        Some(name) => by_name(name, args, wire),
        None => by_kind(wire, args),
    }
}

fn by_name(name: &str, args: &Value, wire: &ToolCallWire) -> Call {
    match name {
        "run_command" => command_call(args, wire),
        "read_file" => match str_field(args, &["Path", "path"]).or_else(|| wire.locations.first().cloned()) {
            Some(path) => Call::Read(Read { path, lines: line_range(args), pages: None }),
            None => other(name, args),
        },
        // One that adds to the end of a file doesn't write it whole, which is what a `Write` says.
        "write_file" if args.get("Append").and_then(Value::as_bool) == Some(true) => other(name, args),
        "write_file" => match (str_field(args, &["Path", "path"]), str_field(args, &["Content", "content"])) {
            (Some(path), Some(content)) => Call::Write(Write { path, content }),
            _ => other(name, args),
        },
        "edit_file" => edit_call(name, args),
        "search_web" => match str_field(args, &["query"]) {
            Some(query) => Call::WebSearch(WebSearch {
                query,
                only_domains: str_field(args, &["domain"]).into_iter().collect(),
                not_domains: Vec::new(),
            }),
            None => other(name, args),
        },
        "invoke_subagent" => subagent_call(args),
        "schedule" => schedule_call(args),
        "run_workflow" => Call::Workflow(Workflow { name: str_field(args, &["Description", "ScriptPath"]) }),
        "ask_question" => Call::Questions,
        "update_steps" => steps_call(name, args),
        "send_message" => message_call(name, args),
        "manage_subagents" => stop_call(name, args),
        "call_mcp_tool" => named_mcp_call(name, args),
        _ => other(name, args),
    }
}

/// `agy` calls every server's tools through `call_mcp_tool`.
fn named_mcp_call(name: &str, args: &Value) -> Call {
    match (str_field(args, &["ServerName"]), str_field(args, &["ToolName"])) {
        (Some(server), Some(tool)) => Call::Mcp {
            server: ServerName::from(server.as_str()),
            tool,
            input: args.get("Arguments").cloned().unwrap_or_default(),
        },
        _ => other(name, args),
    }
}

fn command_call(args: &Value, wire: &ToolCallWire) -> Call {
    let given = str_field(args, &["CommandLine", "command"]);
    // What it does is read only from the command it was given, since a title can say it otherwise.
    let parts = given.as_deref().map_or_else(Vec::new, crate::command_parts::of);
    Call::Command(Command {
        command: given.or_else(|| wire.title.clone()).unwrap_or_default(),
        cwd: None,
        description: str_field(args, &["toolSummary", "description"]),
        // `agy` has no time limit for a command. Its `WaitMsBeforeAsync` is how long it waits before it moves the
        // command to the background.
        timeout_ms: None,
        runs: if args.get("IsDaemon").and_then(Value::as_bool) == Some(true) { Runs::Background } else { Runs::Waits },
        parts,
        unsandboxed: None,
    })
}

fn subagent_call(args: &Value) -> Call {
    Call::Subagent(StartSubagent {
        persona: str_field(args, &["TypeName"]).map(Into::into),
        description: str_field(args, &["Role", "description"]),
        prompt: str_field(args, &["Prompt", "prompt"]).unwrap_or_default(),
        model: str_field(args, &["Model", "model"])
            .filter(|model| model != "inherit")
            .and_then(|model| ModelName::try_from(model).ok()),
        effort: None,
        runs: Runs::Background,
        resumes: None,
    })
}

/// `agy`'s `update_steps` sends the full step checklist each time.
fn steps_call(name: &str, args: &Value) -> Call {
    let Some(items) = args.get("steps").and_then(Value::as_array) else { return other(name, args) };
    let Some(todos) = items.iter().map(step_todo).collect::<Option<Vec<Todo>>>() else { return other(name, args) };
    Call::Todos(TodoList { items: todos, note: None })
}

fn step_todo(item: &Value) -> Option<Todo> {
    let text = str_field(item, &["title"])?;
    let status = match item.get("status").and_then(Value::as_str)? {
        "pending" => TodoStatus::Pending,
        "in_progress" => TodoStatus::InProgress,
        "done" => TodoStatus::Done,
        "skipped" => TodoStatus::Cancelled,
        _ => TodoStatus::Unknown,
    };
    Some(Todo { id: None, text, status, doing: None, priority: None, after: Vec::new() })
}

/// A `Recipient` that starts with `@`, such as `@children`, is several subagents at once, or none.
fn message_call(name: &str, args: &Value) -> Call {
    match (str_field(args, &["Recipient"]), str_field(args, &["Message"])) {
        (Some(recipient), Some(message)) if !recipient.starts_with('@') => {
            Call::MessageSubagent(MessageSubagent { subagent: recipient.into(), message })
        }
        _ => other(name, args),
    }
}

fn stop_call(name: &str, args: &Value) -> Call {
    let named = args.get("ConversationIds").and_then(Value::as_array).map(Vec::as_slice);
    match (str_field(args, &["Action"]).as_deref(), named) {
        (Some("kill"), Some([Value::String(conversation)])) => {
            Call::StopSubagent(StopSubagent { subagent: conversation.as_str().into() })
        }
        _ => other(name, args),
    }
}

/// `agy` gives one edit as the call's own `Target` and `Replacement`, and several as its `Edits`.
fn edit_call(name: &str, args: &Value) -> Call {
    let edits = match args.get("Edits").and_then(Value::as_array) {
        Some(several) => several.iter().map(replace).collect(),
        None => replace(args).map(|one| vec![one]),
    };
    match (str_field(args, &["Path", "path"]), edits) {
        (Some(path), Some(edits)) if !edits.is_empty() => Call::Edit(Edit { path, edits }),
        _ => other(name, args),
    }
}

/// `agy`'s `edit_file` replaces every place a `Target` is, as its tool says.
fn replace(edit: &Value) -> Option<Replace> {
    let old = str_field(edit, &["Target", "old_string"])?;
    let new = edit.get("Replacement").or_else(|| edit.get("new_string")).and_then(Value::as_str)?;
    Some(Replace { old, new: new.to_owned(), replaces: Replaces::Every })
}

fn schedule_call(args: &Value) -> Call {
    let when = if let Some(seconds) = args.get("DurationSeconds").and_then(Value::as_u64) {
        When::After { seconds }
    } else {
        When::Cron {
            expression: str_field(args, &["CronExpression"]).unwrap_or_default(),
            repeats: args.get("MaxIterations").and_then(Value::as_u64) != Some(1),
        }
    };
    Call::Schedule(Schedule { prompt: str_field(args, &["Prompt"]).unwrap_or_default(), when })
}

fn line_range(args: &Value) -> Option<LineRange> {
    let start = args.get("StartLine").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
    let end = args.get("EndLine").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
    match (start, end) {
        (Some(first), Some(last)) => {
            Some(LineRange { first, count: last.checked_sub(first).map(|d| d.saturating_add(1)) })
        }
        (Some(first), None) => Some(LineRange { first, count: None }),
        (None, Some(last)) => Some(LineRange { first: 1, count: Some(last) }),
        (None, None) => None,
    }
}

fn by_kind(wire: &ToolCallWire, args: &Value) -> Call {
    let title = wire.title.as_deref().unwrap_or("tool");
    match wire.kind {
        Some(ToolKindWire::Execute) => Call::Command(Command {
            command: wire.title.clone().unwrap_or_default(),
            cwd: None,
            description: None,
            timeout_ms: None,
            runs: Runs::Waits,
            parts: Vec::new(),
            unsandboxed: None,
        }),
        Some(ToolKindWire::Read) => match wire.locations.first() {
            Some(path) => Call::Read(Read { path: path.clone(), lines: None, pages: None }),
            None => other(title, args),
        },
        _ => other(title, args),
    }
}

fn other(tool: &str, args: &Value) -> Call {
    Call::Other { tool: tool.to_owned(), input: args.clone() }
}

fn str_field(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| value.get(*key).and_then(Value::as_str).map(str::to_owned))
}

pub(super) fn translate_output(call: &Call, wire: &ToolCallWire, cancelling: bool, was_denied: bool) -> CallOutput {
    let raw = wire.raw_output.as_ref().unwrap_or(&Value::Null);
    let failed = wire.status == Some(ToolStatusWire::Failed);
    match call {
        Call::Command(_) => command_output(raw, wire, cancelling, was_denied),
        // Whatever the call, since one this reads as no write or edit can change a file too, as a write that adds to
        // one does.
        _ if let Some(diff) = wire.diff.as_ref().filter(|_| !failed) => changed_file(&diff.path, change(diff)),
        Call::Write(_) | Call::Edit(_) if failed => CallOutput::Words { text: raw_text(raw, wire) },
        Call::Read(_) => {
            let text = raw_text(raw, wire);
            parse_read_lines(&text).map_or(CallOutput::Words { text }, CallOutput::Lines)
        }
        // `agy` leaves out what it did to a large file.
        Call::Write(write) => changed_file(&write.path, None),
        Call::Edit(edit) => changed_file(&edit.path, None),
        Call::Mcp { .. } => {
            let content = vec![McpContent::Text { text: raw_text(raw, wire) }];
            browser_summary::lifted(call, CallOutput::Mcp { content, summary: None, structured: None })
        }
        Call::WriteInput(_)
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
        | Call::Other { .. }
        | Call::Unknown => CallOutput::Words { text: raw_text(raw, wire) },
    }
}

fn command_output(raw: &Value, wire: &ToolCallWire, cancelling: bool, was_denied: bool) -> CallOutput {
    let explicit_text =
        raw.get("output").and_then(Value::as_str).or_else(|| raw.as_str()).or(wire.content_text.as_deref());
    let fallback;
    let raw_out = match explicit_text {
        Some(text) => text,
        None if raw.is_null() => "",
        None => {
            fallback = raw.to_string();
            &fallback
        }
    };
    let about = envelope::read(raw_out);
    let exit_code =
        raw.get("exit_code").and_then(Value::as_i64).and_then(|c| i32::try_from(c).ok()).or(about.exit_code);
    // `agy` reports a command it stopped as failed, and says so before its output. One cancelled with its turn can
    // come with empty output and no `exit_code` instead, where one that ran carries `exit_code`, and one that
    // couldn't start carries error text.
    let stopped = about.stopped
        || (wire.status == Some(ToolStatusWire::Failed)
            && exit_code.is_none()
            && !was_denied
            && (cancelling || (explicit_text.is_some() && about.output.is_empty())));
    let (ended, exit_code) = if stopped { (Ended::Stopped, None) } else { (Ended::Exited, exit_code) };
    CallOutput::Command(CommandOutput {
        output: about.output,
        exit_code,
        ended,
        took_ms: about.took_ms,
        truncated: about.truncated,
    })
}

fn changed_file(path: &str, change: Option<FileChange>) -> CallOutput {
    CallOutput::Changed {
        files: vec![FileOutcome { path: path.to_owned(), change, moved_to: None, diagnostics: Vec::new() }],
    }
}

/// `agy` gives no text before for a file that was empty, as for one the call made.
fn change(diff: &DiffWire) -> Option<FileChange> {
    match &diff.old_text {
        Some(old) => file_change::between(old, &diff.new_text),
        None => Some(FileChange::Created),
    }
}

fn raw_text(raw: &Value, wire: &ToolCallWire) -> String {
    if let Some(text) = wire.content_text.as_deref() {
        return text.to_owned();
    }
    if let Some(s) = raw.as_str() {
        return s.to_owned();
    }
    if let Some(s) = raw.get("output").and_then(Value::as_str) {
        return s.to_owned();
    }
    if raw.is_null() { String::new() } else { raw.to_string() }
}

fn parse_read_lines(raw: &str) -> Option<Lines> {
    let mut iter = raw.lines().peekable();
    while iter.peek().is_some_and(|l| l.starts_with("Created At:") || l.starts_with("Completed At:")) {
        iter.next();
    }
    let header = iter.next()?.strip_prefix("Showing lines ")?;
    let (range, total) = header.split_once(" of ")?;
    let (first, _) = range.split_once('-')?;
    let first: u32 = first.parse().ok()?;
    let total: u32 = total.parse().ok()?;
    let lines = iter
        .map(|line| match line.split_once(": ") {
            Some((num, rest)) if num.chars().all(|c| c.is_ascii_digit()) => rest.to_owned(),
            _ => line.to_owned(),
        })
        .collect();
    Some(Lines { first, lines, total: Some(total) })
}
