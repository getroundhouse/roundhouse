use protocol::computer::{CommandTold, CommandToolName, End, MAX_COMMAND_BYTES, Output, Refusal, ToldState};
use protocol::model::Seq;
use serde_json::{Map, Value, json};

use super::super::{Called, Caller, call_of, key_of};
use super::schemas::LIST;
use crate::hub::computers::{CommandAsked, CommandState, CommandView, ComputerOffered, Ran};

/// Of each stream. An agent's CLI cuts off a longer answer, and the end is what says how a command went.
const SHOWN: usize = 30_000;
const MAX_REASON_BYTES: usize = 2048;

fn invalid(message: impl AsRef<str>) -> Called {
    Called::error("invalid_input", message)
}

fn text<'a>(params: &'a Map<String, Value>, name: &str) -> Result<Option<&'a str>, String> {
    match params.get("arguments").and_then(|args| args.get(name)) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if !text.trim().is_empty() => Ok(Some(text)),
        Some(_) => Err(format!("`{name}` has to be text.")),
    }
}

fn required<'a>(params: &'a Map<String, Value>, name: &str) -> Result<&'a str, String> {
    text(params, name)?.ok_or_else(|| format!("Give `{name}`."))
}

pub(in super::super) async fn list(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let prompt = match params.get("arguments").and_then(|args| args.get("prompt")) {
        None => None,
        Some(value) => {
            let Some(number) = value.as_u64().filter(|n| *n > 0) else {
                return invalid("Give the positive number from [prompt N] in this chat.");
            };
            Some(Seq::new(number))
        }
    };
    let offered = match caller.hub.computers_offered(&caller.chat.chat_id, prompt).await {
        Ok(offered) => offered,
        Err(error) => return Called::error("refused", error.message),
    };
    let computers: Vec<Value> = offered
        .into_iter()
        .map(|ComputerOffered { device, here }| json!({"id":device.id, "name":device.name, "prompt_sent_from":here}))
        .collect();
    Called::record(json!({ "computers":computers }))
}

pub(in super::super) async fn run(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let asked = match asked(params) {
        Ok(asked) => asked,
        Err(why) => return invalid(why),
    };
    let key = key_of(call_of(params).as_ref(), &caller.key);
    let ran = caller.hub.run_on_computer(&caller.chat.chat_id, caller.from, &key, asked).await;
    match ran {
        Ok(view) => shown(view),
        Err(refusal) => Called::error(&code(refusal), refusal.to_string()),
    }
}

fn asked(params: &Map<String, Value>) -> Result<CommandAsked, String> {
    let (command, reason) = (required(params, "command")?, required(params, "reason")?);
    if command.len() > MAX_COMMAND_BYTES || command.contains('\0') {
        return Err("Give a command of at most 64 KiB without null characters.".to_owned());
    }
    if reason.len() > MAX_REASON_BYTES {
        return Err("Give a reason of at most 2048 bytes.".to_owned());
    }
    Ok(CommandAsked {
        device: required(params, "computer")?.into(),
        command: command.to_owned(),
        folder: text(params, "folder")?.map(str::to_owned),
        reason: reason.to_owned(),
    })
}

pub(in super::super) async fn watch(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    match required(params, "command_id") {
        Ok(id) => found(caller.hub.computer_command(&caller.chat.chat_id, &id.into()).await),
        Err(why) => invalid(why),
    }
}

pub(in super::super) async fn stop(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    match required(params, "command_id") {
        Ok(id) => found(caller.hub.stop_computer_command(&caller.chat.chat_id, &id.into()).await),
        Err(why) => invalid(why),
    }
}

fn found(view: Option<CommandView>) -> Called {
    let gone = "This chat has no such command, or its result is no longer kept. If it ran, its result is unknown.";
    view.map_or_else(|| Called::error("unknown_command", gone), shown)
}

fn code(refusal: Refusal) -> String {
    serde_json::to_value(refusal).ok().and_then(|code| code.as_str().map(str::to_owned)).unwrap_or_default()
}

/// The end of a stream as text, and whether anything was left out.
fn end_of(output: &Output) -> (String, bool) {
    let bytes = output.as_slice();
    let from = bytes.len().saturating_sub(SHOWN);
    (String::from_utf8_lossy(&bytes[from..]).into_owned(), from > 0)
}

fn shown(CommandView { id, on, command, folder, state }: CommandView) -> Called {
    let wait = format!("Call {} with this command_id to keep waiting.", CommandToolName::Watch.name());
    let told = |state, message: String| CommandTold {
        command_id: id,
        computer: on,
        command,
        folder,
        state,
        message,
        code: None,
        exit_code: None,
        stdout: String::new(),
        stderr: String::new(),
        truncated: false,
    };
    let told = match state {
        CommandState::Starting | CommandState::Reconnecting => {
            told(ToldState::Starting, format!("Waiting for the computer to confirm the command's status. {wait}"))
        }
        CommandState::WaitingForPerson => {
            told(ToldState::WaitingForPerson, format!("A person hasn't answered yet. {wait}"))
        }
        CommandState::Running => told(ToldState::Running, format!("It's still running. {wait}")),
        CommandState::Done(Ran::Stopped) => told(ToldState::DidntRun, "It was stopped before it started.".to_owned()),
        CommandState::Done(Ran::LostAfterStart) => {
            let lost = told(ToldState::Unknown, "The command started. Its result is unknown.".into());
            let lost = CommandTold { code: Some(Refusal::OutcomeUnknown), ..lost };
            return Called::failed(json!(lost).to_string());
        }
        CommandState::Done(Ran::Refused(refusal)) => {
            let state = if refusal == Refusal::OutcomeUnknown { ToldState::Unknown } else { ToldState::DidntRun };
            let not_there = matches!(refusal, Refusal::NotConnected | Refusal::AccessOff);
            let message = if not_there { format!("{refusal} Nothing ran. See {LIST}.") } else { refusal.to_string() };
            let told = CommandTold { code: Some(refusal), ..told(state, message) };
            return Called::failed(json!(told).to_string());
        }
        CommandState::Done(Ran::Finished(result)) => {
            let (state, message, exit_code) = how_it_ended(result.end);
            let ((stdout, some), (stderr, more)) = (end_of(&result.stdout), end_of(&result.stderr));
            let truncated = result.truncated || some || more;
            CommandTold { exit_code, stdout, stderr, truncated, ..told(state, message) }
        }
    };
    Called::record(json!(told))
}

fn how_it_ended(end: End) -> (ToldState, String, Option<i32>) {
    match end {
        End::Exit(status) => (ToldState::Finished, format!("It exited with status {status}."), Some(status)),
        End::Signalled => (ToldState::Stopped, "It was stopped.".to_owned(), None),
        End::TimedOut => (ToldState::TimedOut, "It was stopped after 30 minutes.".to_owned(), None),
        End::LaunchFailed(why) => (ToldState::DidntRun, format!("It couldn't start: {why}"), None),
        End::Unknown => (ToldState::Unknown, "How it ended isn't known.".to_owned(), None),
    }
}
