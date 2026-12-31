//! Stands in for the `claude` CLI in tests, speaking its stream-json protocol as captured in
//! `crates/agents/tests/claude/contract/mod.rs`.
//!
//! A prompt is a script of `;`-separated commands, run in order. Nothing waits a set time: a command that lasts while
//! a test acts lasts until a file the test makes exists. An unknown `NAME:` command exits with code 2, and any other
//! prompt is answered with nothing.
//!   say:TEXT        Stream TEXT in chunks, then send the finished message.
//!   burst:N:SIZE:FILE  Stream N numbered chunks in one message. After each SIZE chunks, wait for FILE.K,
//!                   where K is the number sent so far.
//!   whole:TEXT      As `say`, in one chunk.
//!   prose:N:SEED    Say N paragraphs of made-up prose, the same for the same SEED.
//!   slow-until:FILE:TEXT  Stream `TEXT0 TEXT1 ` and on until FILE exists. A prompt arriving meanwhile makes
//!                   `FILE.prompted` once queued, and each chunk adds a line to `FILE.said`. See `waiting.rs`.
//!   think-until:FILE:TEXT  The same, thinking rather than speaking.
//!   ponder:N:SEED   Think N paragraphs of made-up prose.
//!   tool:COMMAND    Ask for approval unless in full access, then run COMMAND with `sh -c`. A COMMAND with `rm -rf "$(`
//!                   is asked about in every mode, as the real CLI asks.
//!   edit:N          Edit N lines of `notes.txt` without asking or touching the disk. The result has no patch.
//!   edit:N:WIDTH    Same, with each line at least WIDTH characters long.
//!   hang            A tool that runs until the turn is stopped. Input closing doesn't end it, as it doesn't end the
//!                   real CLI's tool.
//!   hang-until:FILE The same, until FILE exists.
//!   finished:FILE   Make FILE once the turn has sent its successful result.
//!   request-until:FILE  Wait for the model's answer, saying nothing, until FILE exists.
//!   retry-until:FILE  Say the request failed with a 503 and is being tried again, then wait as `request-until` does.
//!   partial:TEXT    Start a message and leave it unfinished.
//!   late:FILE:TEXT  Leave a process holding stdout open until FILE exists, then write TEXT as a delta and a
//!                   `late_marker` line. The worker reads for 5 s after an exit.
//!   recall          Say every prompt this conversation has seen.
//!   crash:CODE      Exit immediately with CODE.
//!   fail:ERROR      Fail the next request to the model with ERROR as its kind, such as `rate_limit`.
//!   env:NAME        Say the value of an environment variable.
//!   effort          Say the effort it's using, as `get_settings` reports it.
//!   keep-effort     From now on, answer a change of effort as if it took, and change nothing.
//!   plan:TEXT       Present a plan, which leaves plan mode if approved for the mode it was entered from, or `default`.
//!   ask:Q?=A/B|*R?=C/D  Ask questions with those options. `*` lets a question take several.
//!   attached        Say what the newest prompt carried besides its script, which is its last text block.
//!   background:FILE Start a background task, which finishes once FILE exists, and the agent picks up by itself to say
//!                   `finished FILE`. If FILE says `after:OTHER`, it picks up once OTHER exists too, and if it says a
//!                   script, it runs that. FILE has to appear whole.
//!   monitor:FILE    The same, started by a `Monitor` call.
//!   agents-ask:N:COMMAND  Start N background subagents, each once the one before has asked, each asking to run
//!                   COMMAND as `tool:` does.
//!   agent-calls:N:TEXT  Start a background subagent for TEXT that makes N calls and reports at once.
//!   agent-until:FILE:TEXT  The same, making one call, writing `There's ` and the rest of its report once FILE exists.
//!   agent-foreground-until:FILE:TEXT  The same in the foreground.
//!   read:FILE       Read FILE, a PNG, as the real CLI reads an image.
//!   advise          Ask the advisor, and get back a reply encrypted only for the model.
//!   advise:TEXT     Same, with TEXT as a reply that can be read.
//!   advise-failed:CODE  Same, failing with the error CODE, such as `overloaded`.
//!   advise-unanswered   Same, with no reply at all.
//!   mcp:TOOL JSON   Call TOOL on the worker's MCP server, which `--mcp-config` names.
//!   mcp:SERVER/TOOL JSON  Same, on another server the file names.
//!
//! `/compact` is no script: the turn only compacts. What a test reads back is kept in `$FAKE_CLAUDE_STATE`:
//! `last-args`, `last-mcp-config`, `last-system-prompt`, `last-subagent-system-prompt`, `read-prompts`, and each
//! conversation, which `--resume` needs and `--session-id` mustn't find.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::needless_pass_by_value,
    reason = "a test program, so it unwraps and takes its values however is shortest"
)]

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{Value, json};

mod account;
mod advisor;
mod asking_subagents;
mod background;
mod cache;
mod compact;
mod fail;
mod mcp;
mod prompt;
mod read;
mod result;
mod settings;
mod subagent;
mod system_prompt;
mod title;
mod tools;
mod turn;
mod waiting;

use prompt::{attached, read_prompt};
pub(crate) use settings::{BEFORE_PLAN, KEEPS_EFFORT, current_effort, current_mode, current_model, set_mode};
use settings::{apply_flag_settings, flag, set_model, start_as_launched};
use turn::run_turn;

type Out = Arc<Mutex<std::io::Stdout>>;

/// Ignores write errors: an orphan keeps working after whoever read its output has gone.
fn emit(out: &Out, value: Value) {
    let mut out = out.lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

#[derive(Clone)]
struct Config {
    session_id: String,
    conversation: PathBuf,
    input: mpsc::Sender<Input>,
}

fn answer_control(out: &Out, request_id: &Value, result: Result<Value, String>) {
    let response = match result {
        Ok(response) => json!({"subtype":"success","request_id":request_id,"response":response}),
        Err(error) => json!({"subtype":"error","request_id":request_id,"error":error}),
    };
    emit(out, json!({"type":"control_response","response":response}));
}

struct Prompt {
    text: String,
    uuid: Option<String>,
}

fn lifecycle(out: &Out, prompt: &Prompt, state: &str) {
    if let Some(uuid) = &prompt.uuid {
        emit(out, json!({"type":"command_lifecycle","command_uuid":uuid,"state":state}));
    }
}

enum Input {
    Prompt(Prompt),
    /// A prompt the agent gives itself, whose turn starts with no state event, as the real CLI's does.
    Resume(Prompt),
    Approval(Value),
    Interrupt,
    Eof,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let state = std::env::var("FAKE_CLAUDE_STATE").map(PathBuf::from);
    if args == ["auth", "status", "--json"] {
        println!("{}", account::auth_status(state.as_deref().ok()));
        return;
    }
    if flag(&args, "--output-format").as_deref() == Some("stream-json") && !args.iter().any(|a| a == "--verbose") {
        eprintln!("Error: When using --print, --output-format=stream-json requires --verbose");
        std::process::exit(1);
    }
    if args.iter().any(|a| a == "--no-session-persistence") {
        if let Ok(state) = &state {
            std::fs::create_dir_all(state).unwrap();
        }
        title::answer(state.as_deref().ok());
        return;
    }
    let state = state.expect("FAKE_CLAUDE_STATE");
    std::fs::create_dir_all(&state).unwrap();
    let out: Out = Arc::new(Mutex::new(std::io::stdout()));

    system_prompt::keep(&args, &state);
    let session_id = conversation_for(&args, &state, &out);
    keep_launch(&args, &state);
    start_as_launched(&args);
    let (input_tx, input_rx) = mpsc::channel();
    let config = Config { conversation: state.join(&session_id), session_id, input: input_tx.clone() };
    mcp::follow_again(&args, &config, &out);
    let (control_out, conversation) = (out.clone(), config.conversation.clone());
    let read = state.join("read-prompts");
    std::thread::spawn(move || read_stdin(input_tx, control_out, &conversation, &read));

    // The real CLI finishes its turn on EOF, then exits.
    let mut queued: VecDeque<Prompt> = VecDeque::new();
    let mut eof = false;
    loop {
        let (prompt, by_itself) = match queued.pop_front() {
            Some(prompt) => (prompt, false),
            None if eof => return,
            None => match input_rx.recv() {
                Ok(Input::Prompt(prompt)) => (prompt, false),
                Ok(Input::Resume(prompt)) => (prompt, true),
                Ok(Input::Interrupt | Input::Approval(_)) => continue,
                Ok(Input::Eof) | Err(_) => return,
            },
        };
        if !by_itself && compact::if_asked(&config, &out, &prompt) {
            continue;
        }
        run_turn(&config, &out, prompt, by_itself, &input_rx, &mut queued, &mut eof);
    }
}

fn conversation_for(args: &[String], state: &Path, out: &Out) -> String {
    if let Some(id) = flag(args, "--resume") {
        if args.iter().any(|arg| arg == "--fork-session") {
            let target = flag(args, "--session-id").expect("a new ID for the fork");
            fork_prompts(Path::new(&id), &state.join(&target));
            return target;
        }
        if !state.join(&id).exists() {
            eprintln!("No conversation found with session ID: {id}");
            emit(
                out,
                json!({"type":"result","subtype":"error_during_execution","is_error":true,
                "errors":[format!("No conversation found with session ID: {id}")],"session_id":id}),
            );
            std::process::exit(1);
        }
        id
    } else {
        let id = flag(args, "--session-id").expect("--session-id or --resume");
        if state.join(&id).exists() {
            eprintln!("Error: Session ID {id} is already in use.");
            std::process::exit(1);
        }
        id
    }
}

/// The stand-in keeps just the prompts it can recall. A seed is history,
/// so its prompts never run as scripts.
fn fork_prompts(source: &Path, target: &Path) {
    let mut saved = std::fs::File::create_new(target).unwrap();
    for line in std::fs::read_to_string(source).unwrap().lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        if row["message"]["role"] == "user"
            && let Some(text) = row["message"]["content"][0]["text"].as_str()
        {
            writeln!(saved, "{text}").unwrap();
        }
    }
}

fn keep_launch(args: &[String], state: &Path) {
    std::fs::write(state.join("last-args"), args.join(" ")).unwrap();
    mcp::connect(args, state);
}

fn read_stdin(input: mpsc::Sender<Input>, out: Out, conversation: &Path, read: &Path) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
        let item = match value["type"].as_str() {
            Some("user") => {
                let prompt = Prompt {
                    text: read_prompt(&value["message"]["content"]),
                    uuid: value["uuid"].as_str().map(str::to_string),
                };
                lifecycle(&out, &prompt, "queued");
                let mut file = std::fs::OpenOptions::new().create(true).append(true).open(read).unwrap();
                writeln!(file, "{}", prompt.text).unwrap();
                Input::Prompt(prompt)
            }
            Some("control_response") => Input::Approval(value["response"].clone()),
            Some("control_request") => {
                let Some(item) = control(&out, &value, conversation) else { continue };
                item
            }
            _ => continue,
        };
        if input.send(item).is_err() {
            return;
        }
    }
    let _ = input.send(Input::Eof);
}

fn control(out: &Out, value: &Value, conversation: &Path) -> Option<Input> {
    match value["request"]["subtype"].as_str() {
        Some("initialize") => {
            answer_control(out, &value["request_id"], Ok(settings::initialize_reply(None)));
        }
        // The real CLI answers before it has ended the turn.
        Some("interrupt") => {
            answer_control(out, &value["request_id"], Ok(Value::Null));
            return Some(Input::Interrupt);
        }
        Some("set_permission_mode") => {
            let mode = value["request"]["mode"].as_str().unwrap_or_default();
            // The real CLI takes `manual` here too, and calls it `default`.
            let mode = if mode == "manual" { "default" } else { mode };
            if ["acceptEdits", "auto", "bypassPermissions", "default", "dontAsk", "plan"].contains(&mode) {
                answer_control(out, &value["request_id"], Ok(json!({"mode":mode})));
                set_mode(out, mode);
            } else {
                answer_control(out, &value["request_id"], Err("Cannot set permission mode".to_string()));
            }
        }
        Some("set_model") => {
            let model = value["request"]["model"].as_str().unwrap_or_default();
            answer_control(out, &value["request_id"], set_model(model));
        }
        Some("apply_flag_settings") => {
            apply_flag_settings(&value["request"]["settings"]);
            answer_control(out, &value["request_id"], Ok(Value::Null));
        }
        Some("get_settings") => {
            let applied = json!({"model": current_model(), "effort": current_effort()});
            answer_control(
                out,
                &value["request_id"],
                Ok(json!({"applied": applied, "effective": settings::effective()})),
            );
        }
        Some("get_context_usage") => {
            answer_control(out, &value["request_id"], account::context_usage(conversation));
        }
        Some("get_usage") => {
            answer_control(out, &value["request_id"], Ok(account::usage(conversation)));
        }
        Some("mcp_reconnect") => {
            let server = value["request"]["serverName"].as_str().unwrap_or_default();
            answer_control(out, &value["request_id"], mcp::reconnect(server));
        }
        Some("mcp_set_servers") => answer_control(out, &value["request_id"], mcp::set(&value["request"]["servers"])),
        other => panic!("unexpected control request {other:?}"),
    }
    None
}

/// Returns true if the turn should stop.
fn pause(rx: &Receiver<Input>, wait: Duration, queued: &mut VecDeque<Prompt>, eof: &mut bool) -> bool {
    match rx.recv_timeout(wait) {
        Ok(Input::Interrupt) => true,
        Ok(Input::Prompt(prompt)) => {
            queued.push_back(prompt);
            waiting::a_prompt_is_queued();
            false
        }
        // Not a prompt anyone sent, so a test waiting for its own isn't told of it.
        Ok(Input::Resume(prompt)) => {
            queued.push_back(prompt);
            false
        }
        Ok(Input::Eof) => {
            *eof = true;
            false
        }
        Ok(Input::Approval(_)) | Err(RecvTimeoutError::Timeout) => false,
        Err(RecvTimeoutError::Disconnected) => unreachable!("`Config` holds a sender for as long as the agent runs"),
    }
}
