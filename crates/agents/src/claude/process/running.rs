use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use compact::ToCompact;
use context::ContextWatch;
use parking_lot::Mutex;
use prompt::user_message;
use protocol::capability::approvals::Decision;
use protocol::capability::settings::{Effort, Settings};
use protocol::model::{ApprovalId, Seq};
use protocol::prompt::Prompt;
use protocol::worker::AgentSpec;
use serde_json::{Value, json};
use tap::Tap;
use tokio::io::AsyncWriteExt;
use tokio::process::ChildStdin;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{Instant, timeout_at};
use tracing::debug;

use super::super::tool_servers::ToolServers;
use super::launch::resolve_binary;
use super::startup::begin;
use super::{compact, context, execution, handoff, prompt, tap};
use crate::jsonrpc::REPLY_WAIT;
use crate::limits::UsageWatch;
use crate::run::Run;
use crate::{AgentError, AgentOptions, AgentOutput, AgentProcess, unattended};

/// A CLI that's still starting runs the user's hooks first, which can take a while.
const CONTROL_REPLY_TIMEOUT: Duration = Duration::from_secs(20);

pub(super) struct Shared {
    pub(super) questions: crate::ChatQuestions,
    pub(super) server_forms: bool,
    /// Held while a prompt is noted and written, and while a relaunch swaps this and replays, so either a prompt is on
    /// the list before the swap or it's written after, never both.
    pub(super) stdin: tokio::sync::Mutex<Option<ChildStdin>>,
    /// A relaunch carries it on with the new CLI's pid. Execution, exit and tool server changes go out
    /// through it. The rest goes out on the readers' and the supervisor's output, once `confirmed` lets it.
    pub(super) run: Run,
    /// Until the CLI reads a prompt or reports a turn, hold back its output and keep the prompts for replay.
    /// A launch with the wrong conversation flag exits before reading a prompt.
    pub(super) confirmed: AtomicBool,
    pub(super) held_output: Mutex<Vec<AgentOutput>>,
    pub(super) unconfirmed_prompts: Mutex<Vec<Value>>,
    /// Orders each change with its output, including spoken replies. Release before waiting for the CLI.
    pub(super) state: tokio::sync::Mutex<execution::Conversation>,
    /// A result, the last pending compaction dropped, or the end of the run.
    pub(super) finished: watch::Sender<()>,
    /// Held while the CLI is given a prompt, a compaction or a setting, so each goes by what the one before left.
    pub(super) controls: tokio::sync::Mutex<()>,
    /// Emptied when the process exits, which tells whoever's waiting.
    pub(super) pending_controls: Mutex<HashMap<String, oneshot::Sender<Result<Value, String>>>>,
    pub(super) tool_servers: Mutex<ToolServers>,
    pub(super) given: Mutex<super::given::Given>,
    pub(super) context: Mutex<ContextWatch>,
    pub(super) usage: Mutex<UsageWatch>,
    /// Set from asking a launch into plan mode until the CLI next reports its mode, starts a turn or refuses, as
    /// `plan` says.
    pub(super) entering_plan: AtomicBool,
    pub(super) tap: Option<Tap>,
    pub(super) covering: super::covering::Covering,
}

pub(in super::super) struct ClaudeProcess {
    pub(super) shared: Arc<Shared>,
}

pub async fn spawn(
    spec: AgentSpec,
    output: mpsc::Sender<AgentOutput>,
    options: AgentOptions,
) -> Result<Arc<dyn AgentProcess>, AgentError> {
    let bin = resolve_binary(&options.binary).ok_or(AgentError::NotInstalled)?;
    spawn_at(bin, spec, output, options).await
}

pub async fn spawn_at(
    bin: PathBuf,
    spec: AgentSpec,
    output: mpsc::Sender<AgentOutput>,
    options: AgentOptions,
) -> Result<Arc<dyn AgentProcess>, AgentError> {
    begin(bin, spec, output, options, None).await
}

pub(super) async fn write_to(
    tap: Option<&Tap>,
    stdin: &mut Option<ChildStdin>,
    value: &Value,
) -> Result<(), AgentError> {
    write_message(tap, stdin, value, AgentError::Write).await
}

/// Tells `tap` before writing, since the CLI can answer before the write returns.
async fn write_message(
    tap: Option<&Tap>,
    stdin: &mut Option<ChildStdin>,
    value: &Value,
    unwritten: fn(io::Error) -> AgentError,
) -> Result<(), AgentError> {
    let stdin = stdin.as_mut().ok_or(AgentError::Exited)?;
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    if let Some(tap) = tap {
        tap.wrote(value);
    }
    let mut rest = line.as_slice();
    if let Err(error) = stdin.write_all_buf(&mut rest).await {
        return Err(if rest.len() == line.len() { unwritten(error) } else { error.into() });
    }
    stdin.flush().await?;
    Ok(())
}

/// Registered for its answer before it's written, so an answer can't arrive first and be missed.
pub(super) struct Asked {
    pub(super) request_id: String,
    pub(super) line: Value,
    pub(super) answer: oneshot::Receiver<Result<Value, String>>,
}

pub(super) fn ask(shared: &Shared, request: &Value) -> Asked {
    let request_id = uuid::Uuid::new_v4().to_string();
    let (answered, answer) = oneshot::channel();
    shared.pending_controls.lock().insert(request_id.clone(), answered);
    let line = json!({"type": "control_request", "request_id": request_id, "request": request});
    Asked { request_id, line, answer }
}

/// How the CLI refuses a request it doesn't know, as `docs/reference/claude-cli.md` records and a contract test checks.
const UNKNOWN_REQUEST: &str = "Unsupported control request subtype";

pub(super) fn refused(why: String) -> AgentError {
    if why.contains(UNKNOWN_REQUEST) { AgentError::UnknownRequest(why) } else { AgentError::Refused(why) }
}

/// Returns what the CLI sent back, or `null` if nothing.
pub(super) async fn control(shared: &Arc<Shared>, request: Value) -> Result<Value, AgentError> {
    let by = Instant::now() + CONTROL_REPLY_TIMEOUT;
    let Asked { request_id, line, answer } = ask(shared, &request);
    let writing = Arc::clone(shared);
    let answered = match unattended::within(by, async move { write(&writing, &line).await }).await {
        Ok(()) => match timeout_at(by, answer).await {
            Ok(Ok(answer)) => answer.map_err(refused),
            Ok(Err(_)) => Err(AgentError::Exited),
            Err(_) => Err(AgentError::NoAnswer),
        },
        Err(unwritten) => Err(unwritten),
    };
    if answered.is_err() {
        shared.pending_controls.lock().remove(&request_id);
    }
    answered
}

/// Reads the effort back, since the CLI answers success to a level it doesn't know and changes nothing.
async fn set_effort(shared: &Arc<Shared>, effort: &Effort) -> Result<(), AgentError> {
    let Some(asked) = super::super::effort::level(effort)? else {
        return Ok(());
    };
    let settings = json!({"effortLevel": asked});
    control(shared, json!({"subtype": "apply_flag_settings", "settings": settings})).await?;
    let read = control(shared, json!({"subtype": "get_settings"})).await?;
    match super::super::effort::applied_effort(&read) {
        Some(applied) if applied == asked => Ok(()),
        applied => Err(AgentError::NotApplied { asked: asked.to_string(), applied: applied.map(String::from) }),
    }
}

async fn write(shared: &Shared, value: &Value) -> Result<(), AgentError> {
    write_to(shared.tap.as_ref(), &mut *shared.stdin.lock().await, value).await
}

/// Written whole even if the caller stops waiting, since the CLI would read whatever came next as the rest of it.
pub(super) async fn write_line(shared: &Arc<Shared>, value: Value) -> Result<(), AgentError> {
    let writing = Arc::clone(shared);
    match unattended::begin(async move { write(&writing, &value).await }).await {
        Ok(written) => written,
        Err(rest) => rest.await.unwrap_or_else(|failed| Err(AgentError::Write(failed.into()))),
    }
}

/// Writes a message that has a `uuid`, with which the CLI says when it takes it, and when it drops one it never took.
pub(super) async fn send(shared: &Shared, message: Value) -> Result<(), AgentError> {
    let mut stdin = shared.stdin.lock().await;
    if shared.confirmed.load(Ordering::SeqCst) {
        // The pipe can close before the supervisor sees the exit. Only a failure on the first write proves a miss.
        return write_message(shared.tap.as_ref(), &mut stdin, &message, |error| {
            if error.kind() == io::ErrorKind::BrokenPipe { AgentError::Exited } else { error.into() }
        })
        .await;
    }
    shared.unconfirmed_prompts.lock().push(message.clone());
    match write_to(shared.tap.as_ref(), &mut stdin, &message).await {
        // A failed launch closes stdin. The supervisor replays this prompt if it relaunches.
        Err(e @ AgentError::Write(_)) => {
            debug!(
                name: "claude.prompt_undelivered",
                error = format!("{e:#}"),
                "A prompt wasn't delivered before the agent opened"
            );
            Ok(())
        }
        written => written,
    }
}

/// An error with [`AgentProcess::is_gone`] false is a refusal of the first setting refused, and the ones before it may
/// already have been taken.
pub(super) async fn change(shared: &Arc<Shared>, settings: &Settings) -> Result<(), AgentError> {
    let before = shared.state.lock().await.selection();
    let changed = apply(shared, settings).await;
    let state = shared.state.lock().await;
    if before != state.selection() {
        state.report(shared).await;
    }
    changed
}

async fn apply(shared: &Arc<Shared>, settings: &Settings) -> Result<(), AgentError> {
    if let Some(model) = &settings.model {
        shared.state.lock().await.settings.model_in_doubt = true;
        let answer = control(shared, json!({"subtype": "set_model", "model": model.as_str()})).await;
        let mut state = shared.state.lock().await;
        state.settings.model_in_doubt = answer.as_ref().is_err_and(|error| !kept(error));
        answer?;
        state.settings.agreed.model.clone_from(model);
    }
    if let Some(mode) = settings.mode {
        let mode = super::super::mode::name(mode).ok_or(AgentError::UnknownMode)?;
        control(shared, json!({"subtype": "set_permission_mode", "mode": mode})).await?;
    }
    if let Some(effort) = &settings.effort {
        shared.state.lock().await.settings.effort_in_doubt = true;
        let answer = set_effort(shared, effort).await;
        let mut state = shared.state.lock().await;
        state.settings.effort_in_doubt = answer.as_ref().is_err_and(|error| !kept(error));
        answer?;
        state.settings.agreed.effort = effort.clone();
    }
    Ok(())
}

/// Whether the CLI said it kept the setting it had.
fn kept(error: &AgentError) -> bool {
    crate::jsonrpc::refused(error) || matches!(error, AgentError::NotApplied { .. } | AgentError::UnknownEffort)
}

impl ClaudeProcess {
    /// A decision the CLI has no form for is refused, and the request stays open.
    pub(in super::super) async fn decide(
        &self,
        approval_id: &ApprovalId,
        decision: &Decision,
    ) -> Result<(), AgentError> {
        let response = {
            let mut state = self.shared.state.lock().await;
            let response = super::super::approvals::response(decision, state.waiting.get(approval_id))
                .ok_or_else(|| AgentError::UnknownRequest("Claude's CLI can't take that decision".into()))?;
            state.waiting.remove(approval_id);
            response
        };
        let line = json!({"type":"control_response","response":{
            "subtype":"success","request_id":approval_id,"response":response,
        }});
        let written = write_line(&self.shared, line).await;
        let mut state = self.shared.state.lock().await;
        if state.answered(approval_id) {
            state.report(&self.shared).await;
        }
        written
    }

    pub(in super::super) async fn interaction(&self, mode: protocol::model::InteractionMode) {
        super::covering::Covering::mode(&self.shared, mode).await;
    }

    /// An error means this process didn't take the request.
    pub(in super::super) async fn ask_to_compact(&self, asked: Seq, keeping: Option<&str>) -> Result<(), AgentError> {
        let text = keeping.map_or_else(|| "/compact".to_string(), |keeping| format!("/compact {keeping}"));
        let _ordered = self.shared.controls.lock().await;
        let uuid = uuid::Uuid::new_v4().to_string();
        let mut message = user_message(&Prompt::new(text), None);
        message["uuid"] = json!(uuid);
        // Before writing, since the CLI can say it took it before the write returns.
        {
            let mut state = self.shared.state.lock().await;
            state.compacts.sent(&uuid, ToCompact { asked, keeping: keeping.map(str::to_string) });
            state.report(&self.shared).await;
        }
        let sending = Arc::clone(&self.shared);
        let sent = unattended::within(Instant::now() + REPLY_WAIT, async move { send(&sending, message).await }).await;
        if sent.is_err() {
            // If it's somehow still running, it mustn't work alongside the replacement that's coming. The request goes
            // to that replacement, so this one mustn't say it dropped it.
            self.shared.state.lock().await.compacts.dropped(&uuid);
            self.shared.run.mark_gone();
            self.shared.run.terminate();
        }
        sent
    }

    pub(in super::super) async fn interrupt(&self) -> Result<(), AgentError> {
        execution::cancel(&self.shared).await
    }

    pub(crate) async fn change(&self, settings: &Settings) -> Result<(), AgentError> {
        let _ordered = self.shared.controls.lock().await;
        change(&self.shared, settings).await
    }
}

#[async_trait]
impl AgentProcess for ClaudeProcess {
    fn abandon(&self) {
        self.shared.run.kill_unless_gone();
    }

    fn capabilities(&self) -> protocol::capability::Capabilities {
        let mut claims = self.shared.questions.claims(super::super::claims::claims());
        if !self.shared.server_forms {
            claims.asking.server_requests = None;
        }
        claims
    }

    async fn control(&self, control: &protocol::capability::Control) -> Result<(), AgentError> {
        super::super::controls::apply(self, control).await
    }

    async fn hand_off(&self, handoff: &crate::Handoff) -> Result<(), crate::NotHandedOff> {
        handoff::give(&self.shared, handoff).await
    }

    async fn set_tool_servers(&self, hubs: Vec<crate::HubToolServer>) -> Result<(), AgentError> {
        ClaudeProcess::set_tool_servers(self, hubs).await
    }

    fn cli(&self) -> Option<crate::CliProcess> {
        self.shared.run.cli()
    }

    fn is_gone(&self) -> bool {
        self.shared.run.is_gone()
    }

    /// Sends SIGTERM rather than closing stdin, because on EOF the CLI finishes the whole turn first. On SIGTERM it
    /// stops its tools itself, which run in process groups apart from the CLI's.
    async fn stop(&self) -> bool {
        self.shared.run.stop().await
    }
}

#[cfg(any(test, feature = "testing"))]
pub async fn spawn_tapped(
    bin: PathBuf,
    spec: AgentSpec,
    output: mpsc::Sender<AgentOutput>,
    options: AgentOptions,
    tap: Tap,
) -> Result<Arc<dyn AgentProcess>, AgentError> {
    begin(bin, spec, output, options, Some(tap)).await
}
