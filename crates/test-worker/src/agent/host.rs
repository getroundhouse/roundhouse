use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use protocol::attachment::AttachmentFile;
use protocol::capability::approvals::Decision;
use protocol::capability::settings::Settings;
use protocol::capability::turns::OwnTurn;
use protocol::capability::{Capabilities, Control};
use protocol::client::ApiError;
use protocol::event::{AgentRunState, EventBody, ExitReason};
use protocol::model::{ApprovalId, RunId, Seq, SessionId};
use protocol::prompt::Prompt;
use protocol::worker::{
    AgentControl, AgentSpec, AgentStarted, AskAnswer, AskId, AskOutcome, TitleFor, TitleReply, WorkerFrame,
};
use tokio::sync::{mpsc, oneshot, watch};

use super::capabilities::{default_compact_handler, default_prompt_handler, merge_settings, scripted_capabilities};
use super::gate::AgentGate;
use super::turn::{AgentTurn, TurnContext};
use crate::handle::WorkerState;
use crate::sender::WorkerSender;

/// Boxed future returned by a [`TurnHandler`].
pub type TurnFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Async handler invoked for each scripted agent turn.
pub type TurnHandler = Arc<dyn Fn(AgentTurn) -> TurnFuture + Send + Sync>;

/// Optional callback answering `WorkerRequest::TitleFor` for scripted tests.
pub type TitleHook = Arc<dyn Fn(&TitleFor) -> Result<TitleReply, ApiError> + Send + Sync>;

/// Shared host for typed in-process scripted agents across a test hub's stand-in workers.
#[derive(Clone)]
pub struct ScriptedAgents {
    inner: Arc<ScriptedInner>,
}

struct ScriptedInner {
    sessions: Mutex<HashMap<SessionId, Arc<RunningSession>>>,
    history: Mutex<HashMap<SessionId, Arc<Mutex<Vec<String>>>>>,
    attachments: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    asks: Arc<Mutex<HashMap<AskId, oneshot::Sender<AskOutcome>>>>,
    started_specs: Mutex<Vec<AgentSpec>>,
    /// What each run claimed as it started, which can change between runs.
    claimed: Mutex<HashMap<RunId, Capabilities>>,
    capabilities: Mutex<Capabilities>,
    on_prompt: Mutex<TurnHandler>,
    queued_turns: Mutex<VecDeque<TurnHandler>>,
    on_compact: Mutex<TurnHandler>,
    title_hook: Mutex<Option<TitleHook>>,
    refuse_change_with: Mutex<Option<ApiError>>,
    next_ask: Arc<AtomicU64>,
    next_id: Arc<AtomicU64>,
    next_turn: AtomicU64,
}

struct RunningSession {
    spec: AgentSpec,
    sender: WorkerSender,
    worker_state: Arc<Mutex<WorkerState>>,
    settings: Arc<Mutex<Settings>>,
    history: Arc<Mutex<Vec<String>>>,
    active: Mutex<Option<ActiveTurn>>,
}

impl RunningSession {
    fn emit(&self, body: EventBody) {
        let _ = self.sender.send(WorkerFrame::AgentEvent {
            session_id: self.spec.session_id.clone(),
            run: self.spec.run,
            body,
            raw: None,
            attachments: Vec::new(),
            seq: None,
            timing: None,
        });
    }
}

struct ActiveTurn {
    id: u64,
    cancel: watch::Sender<bool>,
    decisions: mpsc::UnboundedSender<(ApprovalId, Decision)>,
    steers: mpsc::UnboundedSender<(Seq, Prompt<AttachmentFile>)>,
    /// Closes once the turn's task has ended, and with it the turn.
    ended: watch::Receiver<()>,
}

impl Default for ScriptedAgents {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptedAgents {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(ScriptedInner {
                sessions: Mutex::new(HashMap::new()),
                history: Mutex::new(HashMap::new()),
                attachments: Arc::new(Mutex::new(HashMap::new())),
                asks: Arc::new(Mutex::new(HashMap::new())),
                started_specs: Mutex::new(Vec::new()),
                claimed: Mutex::new(HashMap::new()),
                capabilities: Mutex::new(scripted_capabilities()),
                on_prompt: Mutex::new(default_prompt_handler()),
                queued_turns: Mutex::new(VecDeque::new()),
                on_compact: Mutex::new(default_compact_handler()),
                title_hook: Mutex::new(None),
                refuse_change_with: Mutex::new(None),
                next_ask: Arc::new(AtomicU64::new(0)),
                next_id: Arc::new(AtomicU64::new(0)),
                next_turn: AtomicU64::new(0),
            }),
        }
    }

    pub fn gate(&self) -> AgentGate {
        AgentGate::new()
    }

    pub fn on_prompt<F, Fut>(&self, handler: F)
    where
        F: Fn(AgentTurn) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        *self.inner.on_prompt.lock() = Arc::new(move |turn| Box::pin(handler(turn)));
    }

    /// Queues a one-shot turn handler consumed in FIFO order ahead of [`on_prompt`](Self::on_prompt).
    pub fn queue_turn<F, Fut>(&self, handler: F)
    where
        F: Fn(AgentTurn) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.inner.queued_turns.lock().push_back(Arc::new(move |turn| Box::pin(handler(turn))));
    }

    pub fn on_compact<F, Fut>(&self, handler: F)
    where
        F: Fn(AgentTurn) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        *self.inner.on_compact.lock() = Arc::new(move |turn| Box::pin(handler(turn)));
    }

    pub fn set_title_hook(&self, hook: Option<TitleHook>) {
        *self.inner.title_hook.lock() = hook;
    }

    pub fn set_capabilities(&self, capabilities: Capabilities) {
        *self.inner.capabilities.lock() = capabilities;
    }

    pub fn refuse_changes(&self, error: Option<ApiError>) {
        *self.inner.refuse_change_with.lock() = error;
    }

    pub fn started_specs(&self) -> Vec<AgentSpec> {
        self.inner.started_specs.lock().clone()
    }

    pub fn claimed(&self) -> HashMap<RunId, Capabilities> {
        self.inner.claimed.lock().clone()
    }

    /// Starts an agent-initiated [`OwnTurn`] on an already-started session, returning `false` if not running.
    pub fn own_turn<F, Fut>(&self, session_id: &SessionId, why: OwnTurn, handler: F) -> bool
    where
        F: FnOnce(AgentTurn) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let Some(session) = self.inner.sessions.lock().get(session_id).cloned() else { return false };
        let (turn_id, turn, ended) = self.begin_turn(&session, Seq::default(), Prompt::new(""));
        tokio::spawn(async move {
            let _ended = ended;
            turn.event(EventBody::OwnTurn(why));
            turn.event(EventBody::AgentState { state: AgentRunState::Running });
            handler(turn).await;
            clear_active(&session, turn_id);
        });
        true
    }

    pub(crate) fn record_attachment(&self, path: String, bytes: Vec<u8>) {
        self.inner.attachments.lock().insert(path, bytes);
    }

    pub(crate) fn title_for(&self, asked: &TitleFor) -> Option<Result<TitleReply, ApiError>> {
        let hook = self.inner.title_hook.lock().clone()?;
        Some(hook(asked))
    }

    pub(crate) fn deliver_answer(&self, answer: AskAnswer) {
        if let Some(tx) = self.inner.asks.lock().remove(&answer.answer) {
            let _ = tx.send(answer.outcome);
        }
    }

    pub(crate) fn start(
        &self,
        spec: AgentSpec,
        sender: WorkerSender,
        worker_state: Arc<Mutex<WorkerState>>,
    ) -> AgentStarted {
        let capabilities = self.inner.capabilities.lock().clone();
        if let Some(existing) = self.inner.sessions.lock().get(&spec.session_id)
            && existing.spec.run == spec.run
        {
            return AgentStarted {
                pid: std::process::id(),
                run: spec.run,
                already_running: true,
                capabilities: Box::new(capabilities),
            };
        }
        self.inner.started_specs.lock().push(spec.clone());
        self.inner.claimed.lock().insert(spec.run, capabilities.clone());
        let history = self
            .inner
            .history
            .lock()
            .entry(spec.session_id.clone())
            .or_insert_with(|| Arc::new(Mutex::new(Vec::new())))
            .clone();
        let settings = Arc::new(Mutex::new(spec.settings.clone()));
        let run = spec.run;
        let session = Arc::new(RunningSession {
            spec: spec.clone(),
            sender,
            worker_state,
            settings,
            history,
            active: Mutex::new(None),
        });
        if let Some(old) = self.inner.sessions.lock().insert(spec.session_id, session) {
            cancel_active(&old);
        }
        AgentStarted { pid: std::process::id(), run, already_running: false, capabilities: Box::new(capabilities) }
    }

    pub(crate) fn control(&self, control: AgentControl) -> Result<bool, ApiError> {
        let Some(session) = self.inner.sessions.lock().get(&control.session_id).cloned() else {
            return Ok(false);
        };
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "scripted agent only intercepts prompt, compact, cancel, decide, and settings changes"
        )]
        match control.control {
            Control::Prompt { seq, prompt, .. } | Control::Note { seq, prompt } => {
                if let Some(active) = session.active.lock().as_ref() {
                    let _ = active.steers.send((seq, prompt));
                    return Ok(true);
                }
                self.spawn_prompt(session, seq, prompt);
            }
            Control::Compact { asked, keeping } => {
                self.spawn_compact(session, asked, keeping);
            }
            Control::Cancel => cancel_active(&session),
            Control::Decide { approval, decision } => {
                if let Some(active) = session.active.lock().as_ref() {
                    let _ = active.decisions.send((approval, decision));
                }
            }
            Control::Change(change) => {
                if let Some(err) = self.inner.refuse_change_with.lock().clone() {
                    return Err(err);
                }
                let changed_mode = change.mode;
                merge_settings(&mut session.settings.lock(), change);
                if let Some(mode) = changed_mode {
                    session.emit(EventBody::AgentMode { mode, from: None });
                }
            }
            _ => {}
        }
        Ok(true)
    }

    /// Exits once the turn it cancels has ended, as an agent that's asked to stop does.
    pub(crate) fn stop(&self, session_id: &SessionId) -> Option<oneshot::Receiver<()>> {
        let session = self.inner.sessions.lock().remove(session_id)?;
        cancel_active(&session);
        let mut ended = session.active.lock().as_ref().map(|active| active.ended.clone());
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            if let Some(ended) = ended.as_mut() {
                // Never sent: it closes as the turn's task ends.
                let _ = ended.changed().await;
            }
            session.emit(EventBody::AgentExited {
                reason: ExitReason::Requested,
                code: None,
                signal: Some(15),
                stderr_tail: Vec::new(),
            });
            let _ = tx.send(());
        });
        Some(rx)
    }

    fn spawn_prompt(&self, session: Arc<RunningSession>, seq: Seq, prompt: Prompt<AttachmentFile>) {
        session.history.lock().push(prompt.text.clone());
        let handler = self.inner.queued_turns.lock().pop_front().unwrap_or_else(|| self.inner.on_prompt.lock().clone());
        let (turn_id, turn, ended) = self.begin_turn(&session, seq, prompt);
        tokio::spawn(async move {
            let _ended = ended;
            emit_turn_start(&turn, seq);
            handler(turn).await;
            clear_active(&session, turn_id);
        });
    }

    fn spawn_compact(&self, session: Arc<RunningSession>, asked: Seq, keeping: Option<String>) {
        let handler = self.inner.on_compact.lock().clone();
        let (turn_id, turn, ended) = self.begin_turn(&session, asked, Prompt::new(keeping.unwrap_or_default()));
        tokio::spawn(async move {
            let _ended = ended;
            turn.event(EventBody::PromptTaken { prompt: asked });
            turn.event(EventBody::AgentState { state: AgentRunState::Running });
            handler(turn).await;
            clear_active(&session, turn_id);
        });
    }

    /// The sender it gives is the turn's task's to hold until it ends.
    fn begin_turn(
        &self,
        session: &Arc<RunningSession>,
        seq: Seq,
        prompt: Prompt<AttachmentFile>,
    ) -> (u64, AgentTurn, watch::Sender<()>) {
        let turn_id = self.inner.next_turn.fetch_add(1, Ordering::Relaxed) + 1;
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (decisions_tx, decisions_rx) = mpsc::unbounded_channel();
        let (steers_tx, steers_rx) = mpsc::unbounded_channel();
        let (ended_tx, ended) = watch::channel(());
        *session.active.lock() =
            Some(ActiveTurn { id: turn_id, cancel: cancel_tx, decisions: decisions_tx, steers: steers_tx, ended });
        let ctx = TurnContext {
            sender: session.sender.clone(),
            spec: session.spec.clone(),
            settings: Arc::clone(&session.settings),
            history: Arc::clone(&session.history),
            attachments: Arc::clone(&self.inner.attachments),
            asks: Arc::clone(&self.inner.asks),
            next_ask: Arc::clone(&self.inner.next_ask),
            next_id: Arc::clone(&self.inner.next_id),
            worker_state: Arc::clone(&session.worker_state),
            cancel: cancel_rx,
            decisions: decisions_rx,
            steers: steers_rx,
        };
        (turn_id, AgentTurn::new(seq, prompt, ctx), ended_tx)
    }
}

fn emit_turn_start(turn: &AgentTurn, seq: Seq) {
    let settings = turn.settings();
    turn.event(EventBody::PromptTaken { prompt: seq });
    turn.event(EventBody::AgentInit {
        launch_only: false,
        recovered: false,
        agent_session_id: Some(turn.session_id.as_str().into()),
        model: settings.model.map(|m| m.as_str().to_string()),
        cwd: Some(turn.spec().cwd.clone()),
        mode: settings.mode,
        agent_version: None,
    });
    turn.event(EventBody::AgentState { state: AgentRunState::Running });
}

fn cancel_active(session: &RunningSession) {
    if let Some(active) = session.active.lock().as_ref() {
        let _ = active.cancel.send(true);
    }
}

fn clear_active(session: &RunningSession, turn_id: u64) {
    let mut active = session.active.lock();
    if active.as_ref().is_some_and(|a| a.id == turn_id) {
        *active = None;
    }
}
