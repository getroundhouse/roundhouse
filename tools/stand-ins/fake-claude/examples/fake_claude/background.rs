//! Work left running in the background, listed whole each time it changes, as the real CLI does.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::json;

use crate::turn::Turn;
use crate::{Config, Input, Out, Prompt, emit};

const POLL: Duration = Duration::from_millis(20);

static TASKS: Mutex<Vec<Task>> = Mutex::new(Vec::new());
static TERMINATED: AtomicBool = AtomicBool::new(false);

struct Task {
    id: String,
    /// Its `task_type`: `local_bash` for a command or a monitor, `local_agent` for a subagent, and `mcp_task` for a
    /// tool's task.
    kind: &'static str,
    description: String,
}

#[derive(Clone, Copy)]
pub(crate) enum Call {
    Command,
    Monitor,
}

impl Call {
    pub(crate) fn read(command: &str) -> Option<(Call, &str)> {
        let command_for = command.strip_prefix("background:").map(|file| (Call::Command, file));
        command_for.or_else(|| command.strip_prefix("monitor:").map(|file| (Call::Monitor, file)))
    }
}

/// The lines come in the real CLI's order: the call, the list with its task, the `task_started` that names the call,
/// then the call's result.
#[expect(
    clippy::disallowed_methods,
    reason = "the pace a background task looks again for the file it waits for, as the real CLI's command does"
)]
pub(crate) fn start(turn: &mut Turn, call: Call, file: &str) -> bool {
    let command = format!("until [ -e {file} ]; do sleep 0.05; done");
    let description = format!("Wait for {file}");
    let tool_use_id = match call {
        Call::Command => {
            let input = json!({"command":command,"description":description,"run_in_background":true});
            turn.named_tool_use("Bash", input)
        }
        Call::Monitor => turn.named_tool_use("Monitor", json!({"command":command,"description":description})),
    };
    let id = format!("task_{tool_use_id}");
    started(turn.config, turn.out, &id, "local_bash", &tool_use_id, &description);
    turn.tool_result(&tool_use_id, &format!("Command running in background with ID: {id}"), false);
    watch_for_sigterm(turn.config, turn.out);
    let (config, out, file) = (turn.config.clone(), turn.out.clone(), PathBuf::from(file));
    std::thread::spawn(move || {
        while !file.exists() {
            std::thread::sleep(POLL);
        }

        let said = std::fs::read_to_string(&file).unwrap_or_default();
        let said = said.trim();
        let (after, told) = match said.strip_prefix("after:") {
            Some(after) => (Some(PathBuf::from(after)), None),
            None => (None, Some(said).filter(|said| !said.is_empty())),
        };
        let told = told.map_or_else(|| format!("say:finished {}", file.display()), str::to_string);
        finished(&config, &out, &id, "completed");
        while after.as_ref().is_some_and(|after| !after.exists()) {
            std::thread::sleep(POLL);
        }
        pick_up_again(&config, told);
    });
    false
}

pub(crate) fn started(config: &Config, out: &Out, id: &str, kind: &'static str, tool_use_id: &str, description: &str) {
    listed(config, out, id, kind, description);
    emit(
        out,
        json!({"type":"system","subtype":"task_started","task_id":id,"tool_use_id":tool_use_id,"task_type":kind,
        "description":description,"session_id":config.session_id}),
    );
}

pub(crate) fn finished(config: &Config, out: &Out, id: &str, status: &str) {
    notify(config, out, id, status);
    unlisted(config, out, id);
}

pub(crate) fn pick_up_again(config: &Config, told: String) {
    let _ = config.input.send(Input::Resume(Prompt { text: told, uuid: None }));
}

pub(crate) fn listed(config: &Config, out: &Out, id: &str, kind: &'static str, description: &str) {
    let mut tasks = TASKS.lock();
    tasks.push(Task { id: id.to_string(), kind, description: description.to_string() });
    list(config, out, &tasks);
}

pub(crate) fn unlisted(config: &Config, out: &Out, id: &str) {
    let mut tasks = TASKS.lock();
    tasks.retain(|task| task.id != id);
    list(config, out, &tasks);
}

/// Takes the list locked, so with several tasks ending at once on threads of their own, the last list written is the
/// list as it is.
fn list(config: &Config, out: &Out, tasks: &[Task]) {
    let tasks: Vec<_> = tasks
        .iter()
        .map(|task| json!({"task_id":task.id,"task_type":task.kind,"description":task.description}))
        .collect();
    emit(
        out,
        json!({"type":"system","subtype":"background_tasks_changed","tasks":tasks,"session_id":config.session_id}),
    );
}

fn notify(config: &Config, out: &Out, id: &str, status: &str) {
    emit(
        out,
        json!({"type":"system","subtype":"task_notification","task_id":id,"status":status,
        "session_id":config.session_id}),
    );
}

extern "C" fn on_sigterm(_: libc::c_int) {
    TERMINATED.store(true, Ordering::SeqCst);
}

/// From the first task on, SIGTERM stops every task and reports it, then exits, as the real CLI does.
#[expect(
    clippy::disallowed_methods,
    reason = "the pace the agent looks again whether SIGTERM has come, since a signal's handler can only set a flag"
)]
pub(crate) fn watch_for_sigterm(config: &Config, out: &Out) {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    // SAFETY: the handler only stores to an atomic, which is async-signal-safe.
    unsafe { libc::signal(libc::SIGTERM, on_sigterm as *const () as libc::sighandler_t) };
    let (config, out) = (config.clone(), out.clone());
    std::thread::spawn(move || {
        while !TERMINATED.load(Ordering::SeqCst) {
            std::thread::sleep(POLL);
        }
        let mut tasks = TASKS.lock();
        let stopped: Vec<_> = tasks.drain(..).collect();
        // A tool's task goes with no word of it, and with only those listed, the real CLI writes nothing at all.
        let others: Vec<_> = stopped.iter().filter(|task| task.kind != "mcp_task").collect();
        for task in &others {
            notify(&config, &out, &task.id, "stopped");
        }
        if !others.is_empty() {
            list(&config, &out, &tasks);
        }
        std::process::exit(143);
    });
}
