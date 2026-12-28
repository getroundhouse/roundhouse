use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use agents::{
    Activity, AgentError, AgentForeground, AgentOutput, AgentProcess, CliProcess, ExecutionReport, Handoff,
    HandoffOutcome, HubToolServer, NotHandedOff, TurnId,
};
use async_trait::async_trait;
use parking_lot::Mutex;
use protocol::attachment::{AttachmentFile, NewAttachment};
use protocol::capability::approvals::Decision;
use protocol::capability::settings::Settings;
use protocol::capability::{Capabilities, Control};
use protocol::event::{AgentRunState, EventBody, ExitReason};
use protocol::model::{ApprovalId, ClientMessageId, Seq};
use protocol::prompt::{ModelSelection, Prompt};
use protocol::worker::AgentSpec;
use tokio::sync::{mpsc, oneshot, watch};

use super::capabilities::{compact, merge_settings};
use super::host::ScriptedAgents;
use super::turn::AgentTurn;
use crate::serve::Links;

/// Numbers the turns and messages of every run, so none repeats.
static NAMED: AtomicU64 = AtomicU64::new(0);

pub(super) fn next_name(prefix: &str) -> String {
    format!("{prefix}-{}", NAMED.fetch_add(1, Ordering::Relaxed) + 1)
}

/// What a run is launched with.
pub(super) struct Launched {
    pub(super) spec: AgentSpec,
    pub(super) selection: ModelSelection,
    pub(super) links: Arc<Links>,
    pub(super) output: mpsc::Sender<AgentOutput>,
    /// Set once it has exited.
    pub(super) gone: watch::Sender<bool>,
}

pub(super) struct Run {
    /// For its turns to keep.
    this: Weak<Self>,
    pub(super) agents: ScriptedAgents,
    pub(super) spec: AgentSpec,
    capabilities: Capabilities,
    pub(super) links: Arc<Links>,
    pub(super) history: Arc<Mutex<Vec<String>>>,
    output: mpsc::UnboundedSender<Saying>,
    gone: watch::Sender<bool>,
    runs_with: Mutex<(ModelSelection, Settings)>,
    /// Held while a turn begins, ends or is steered, so a prompt goes to one that will read it.
    turn: Mutex<Option<ActiveTurn>>,
}

enum Saying {
    Output(Box<AgentOutput>),
    /// Sent once the session has read everything before it.
    Read(oneshot::Sender<()>),
}

struct ActiveTurn {
    id: TurnId,
    cancel: watch::Sender<bool>,
    decisions: mpsc::UnboundedSender<(ApprovalId, Decision)>,
    steers: mpsc::UnboundedSender<Handoff>,
    /// Closes once the turn's task has ended.
    ended: watch::Receiver<()>,
}

/// What a turn reads of what the hub asks meanwhile.
pub(super) struct Asked {
    pub(super) cancel: watch::Receiver<bool>,
    pub(super) decisions: mpsc::UnboundedReceiver<(ApprovalId, Decision)>,
    pub(super) steers: mpsc::UnboundedReceiver<Handoff>,
}

impl Run {
    pub(super) fn start(
        agents: ScriptedAgents,
        launched: Launched,
        capabilities: Capabilities,
        history: Arc<Mutex<Vec<String>>>,
    ) -> Arc<Self> {
        let Launched { spec, selection, links, output, gone } = launched;
        let (said, saying) = mpsc::unbounded_channel();
        tokio::spawn(pass_on(saying, output));
        let runs_with = Mutex::new((selection, spec.settings.clone()));
        let run = Arc::new_cyclic(|this| Self {
            this: this.clone(),
            agents,
            spec,
            capabilities,
            links,
            history,
            output: said,
            gone,
            runs_with,
            turn: Mutex::new(None),
        });
        run.now(Activity::Idle);
        run
    }

    /// Says nothing once it has exited.
    pub(super) fn say(&self, output: AgentOutput) {
        if !self.is_gone() {
            let _nobody_reads = self.output.send(Saying::Output(Box::new(output)));
        }
    }

    /// Once the session has published everything it has said so far.
    pub(super) fn published(&self) -> impl Future<Output = ()> + use<> {
        let (read, all_read) = oneshot::channel();
        let _nobody_reads = self.output.send(Saying::Read(read));
        async move {
            let _read_or_over = all_read.await;
        }
    }

    pub(super) fn event(&self, body: EventBody, attachments: Vec<NewAttachment>) {
        if let EventBody::AgentExited { reason, code, signal, stderr_tail } = body {
            return self.exit(code, signal, stderr_tail, reason == ExitReason::Requested);
        }
        self.say(AgentOutput::Event { body, timing: AgentOutput::worker_time(), raw: None, attachments });
    }

    pub(super) fn now(&self, activity: Activity) {
        let selection = self.runs_with.lock().0.clone();
        let foreground = AgentForeground { activity, takes_input: true, selection };
        self.say(AgentOutput::Execution(ExecutionReport::Foreground(foreground)));
    }

    pub(super) fn settle(&self, prompt: ClientMessageId, outcome: HandoffOutcome) {
        self.say(AgentOutput::Execution(ExecutionReport::Handoff { prompt, outcome }));
    }

    pub(super) fn settings(&self) -> Settings {
        self.runs_with.lock().1.clone()
    }

    pub(super) fn run_with(&self, asked: ModelSelection) {
        let mut runs_with = self.runs_with.lock();
        let (selection, settings) = &mut *runs_with;
        settings.model = Some(asked.model.clone());
        settings.effort = Some(asked.effort.clone());
        settings.speed = (!asked.speed.is_standard()).then(|| asked.speed.clone());
        *selection = asked;
    }

    fn change(&self, change: Settings) {
        let mut runs_with = self.runs_with.lock();
        let (selection, settings) = &mut *runs_with;
        merge_settings(settings, change);
        if let Some(model) = &settings.model {
            selection.model = model.clone();
        }
        if let Some(effort) = &settings.effort {
            selection.effort = effort.clone();
        }
    }

    /// `false` if none could start, since it's in one already or has exited.
    pub(super) fn own_turn<F, Fut>(&self, why: EventBody, handler: F) -> bool
    where
        F: FnOnce(AgentTurn) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let mut turn = self.turn.lock();
        if turn.is_some() || self.is_gone() {
            return false;
        }
        let begun = |begun: &AgentTurn| {
            begun.event(why);
            begun.event(EventBody::AgentState { state: AgentRunState::Running });
        };
        *turn = self.begin(None, Prompt::new(""), begun, handler);
        true
    }

    fn give(&self, handoff: &Handoff) {
        let mut turn = self.turn.lock();
        let Handoff { id, prompt, context: _ } = handoff.clone();
        if let Some(turn) = &*turn {
            if prompt.separate_turn {
                self.settle(id, HandoffOutcome::Blocked);
            } else {
                let _over = turn.steers.send(handoff.clone());
            }
            return;
        }
        let Some(handler) = self.agents.next_turn() else { return };
        if let Some(selection) = prompt.selection.clone() {
            self.run_with(*selection);
        }
        self.history.lock().push(prompt.text.clone());
        self.event(self.opened(), Vec::new());
        let begun = |begun: &AgentTurn| {
            self.settle(id, HandoffOutcome::Accepted { turn: Some(begun.id.clone()) });
            begun.event(EventBody::AgentState { state: AgentRunState::Running });
        };
        *turn = self.begin(None, prompt, begun, move |turn| handler(turn));
    }

    fn compact(&self, asked: Seq, keeping: Option<String>) -> Result<(), AgentError> {
        let mut turn = self.turn.lock();
        if turn.is_some() {
            return Err(AgentError::AfterTheTurn);
        }
        let begun = |begun: &AgentTurn| {
            begun.event(EventBody::PromptTaken { prompt: asked });
            begun.event(EventBody::AgentState { state: AgentRunState::Running });
        };
        *turn = self.begin(Some(asked), Prompt::new(keeping.unwrap_or_default()), begun, compact);
        Ok(())
    }

    fn begin<F, Fut>(
        &self,
        compaction: Option<Seq>,
        prompt: Prompt<AttachmentFile>,
        begun: impl FnOnce(&AgentTurn),
        handler: F,
    ) -> Option<ActiveTurn>
    where
        F: FnOnce(AgentTurn) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let run = self.this.upgrade()?;
        let id = TurnId::from(next_name("turn").as_str());
        let (cancel, cancelled) = watch::channel(false);
        let (decisions, decided) = mpsc::unbounded_channel();
        let (steers, steered) = mpsc::unbounded_channel();
        let (ending, ended) = watch::channel(());
        let asked = Asked { cancel: cancelled, decisions: decided, steers: steered };
        self.now(Activity::Running(Some(id.clone())));
        let turn = AgentTurn::new(run, id.clone(), compaction, prompt, asked);
        begun(&turn);
        tokio::spawn(async move {
            let _ending = ending;
            handler(turn).await;
        });
        Some(ActiveTurn { id, cancel, decisions, steers, ended })
    }

    /// Says how it ended and that the agent is free, then gives back what it was steered with and never read.
    pub(super) fn end(&self, id: &TurnId, body: EventBody, steers: &mut mpsc::UnboundedReceiver<Handoff>) {
        let mut turn = self.turn.lock();
        if turn.take_if(|turn| turn.id == *id).is_none() {
            return;
        }
        self.event(body, Vec::new());
        self.event(EventBody::AgentState { state: AgentRunState::Idle }, Vec::new());
        self.now(Activity::Idle);
        while let Ok(steer) = steers.try_recv() {
            self.settle(steer.id, HandoffOutcome::Blocked);
        }
    }

    /// Resolves once the turn's task has ended.
    async fn cancel(&self) {
        let ended = self.turn.lock().as_ref().map(|turn| {
            turn.cancel.send_replace(true);
            turn.ended.clone()
        });
        if let Some(mut ended) = ended {
            // Never sent: it closes.
            let _closed = ended.changed().await;
        }
    }

    fn exit(&self, code: Option<i32>, signal: Option<i32>, stderr_tail: Vec<String>, requested: bool) {
        let turn = self.turn.lock().take();
        if let Some(turn) = turn {
            turn.cancel.send_replace(true);
        }
        self.say(AgentOutput::Exited { code, signal, stderr_tail, requested });
        self.gone.send_replace(true);
    }

    fn opened(&self) -> EventBody {
        let settings = self.settings();
        EventBody::AgentInit {
            launch_only: false,
            recovered: false,
            agent_session_id: Some(self.spec.session_id.as_str().into()),
            model: settings.model.map(|model| model.as_str().to_owned()),
            cwd: Some(self.spec.cwd.clone()),
            mode: settings.mode,
            agent_version: None,
        }
    }
}

async fn pass_on(mut saying: mpsc::UnboundedReceiver<Saying>, output: mpsc::Sender<AgentOutput>) {
    let mut foreground = None;
    while let Some(next) = saying.recv().await {
        let next = match next {
            Saying::Output(next) => *next,
            Saying::Read(read) => {
                // The session reads one at a time, so it has dealt with the rest once it takes a repeat, which
                // publishes nothing.
                if let Some(repeat) = foreground.clone() {
                    let _over = output.send(AgentOutput::Execution(ExecutionReport::Foreground(repeat))).await;
                    let _over = output.reserve().await;
                }
                let _nobody_waits = read.send(());
                continue;
            }
        };
        if let AgentOutput::Execution(ExecutionReport::Foreground(now)) = &next {
            foreground = Some(now.clone());
        }
        let last = matches!(next, AgentOutput::Exited { .. });
        if output.send(next).await.is_err() || last {
            // Nothing can follow an exit, so whoever waits hears once the session has taken it.
            output.closed().await;
            return;
        }
    }
}

#[async_trait]
impl AgentProcess for Run {
    fn abandon(&self) {
        self.exit(None, Some(9), Vec::new(), true);
    }

    fn capabilities(&self) -> Capabilities {
        self.capabilities.clone()
    }

    async fn control(&self, control: &Control) -> Result<(), AgentError> {
        if self.is_gone() {
            return Err(AgentError::Exited);
        }
        #[expect(clippy::wildcard_enum_match_arm, reason = "it agrees to the rest and does nothing")]
        match control {
            Control::Cancel => self.cancel().await,
            Control::Compact { asked, keeping } => return self.compact(*asked, keeping.clone()),
            Control::Decide { approval, decision } => {
                if let Some(turn) = &*self.turn.lock() {
                    let _over = turn.decisions.send((approval.clone(), decision.clone()));
                }
            }
            Control::Change(change) => {
                self.change(change.clone());
                if let Some(mode) = change.mode {
                    self.event(EventBody::AgentMode { mode, from: None }, Vec::new());
                }
            }
            _ => {}
        }
        Ok(())
    }

    async fn hand_off(&self, handoff: &Handoff) -> Result<(), NotHandedOff> {
        if self.is_gone() {
            return Err(NotHandedOff::Gone);
        }
        self.give(handoff);
        Ok(())
    }

    async fn set_tool_servers(&self, _: Vec<HubToolServer>) -> Result<(), AgentError> {
        Ok(())
    }

    fn cli(&self) -> Option<CliProcess> {
        None
    }

    fn is_gone(&self) -> bool {
        *self.gone.borrow()
    }

    async fn stop(&self) -> bool {
        self.cancel().await;
        if !self.is_gone() {
            self.exit(None, Some(15), Vec::new(), true);
        }
        true
    }
}
