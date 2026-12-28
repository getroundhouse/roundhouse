use std::collections::{HashMap, VecDeque};
use std::pin::Pin;
use std::sync::{Arc, Weak};

use agents::{AgentOutput, AgentProcess};
use parking_lot::Mutex;
use protocol::capability::turns::OwnTurn;
use protocol::capability::{Capabilities, Report};
use protocol::client::ApiError;
use protocol::event::EventBody;
use protocol::model::{RunId, SessionId};
use protocol::worker::AgentSpec;
use protocol::worker::one_off::{TitleFor, TitleReply};

use super::capabilities::{default_prompt_handler, scripted_capabilities};
use super::process::{Launched, Run};
use super::turn::AgentTurn;

type TurnFuture = Pin<Box<dyn Future<Output = ()> + Send>>;
pub(super) type TurnHandler = Arc<dyn Fn(AgentTurn) -> TurnFuture + Send + Sync>;

/// Answers a request for a title.
pub type TitleHook = Arc<dyn Fn(&TitleFor) -> Result<TitleReply, ApiError> + Send + Sync>;

/// What every agent of a test's workers does. Clones share it.
#[derive(Clone)]
pub struct ScriptedAgents(Arc<Mutex<Script>>);

struct Script {
    finished: bool,
    running: HashMap<SessionId, Weak<Run>>,
    /// Every prompt each chat's agents took, which outlasts a run as a CLI's own record of the conversation does.
    history: HashMap<SessionId, Arc<Mutex<Vec<String>>>>,
    attachments: HashMap<String, Vec<u8>>,
    started: Vec<AgentSpec>,
    /// What each run claimed as it started, which can change between runs.
    claimed: HashMap<RunId, Capabilities>,
    capabilities: Capabilities,
    /// `None` leaves every prompt unanswered.
    on_prompt: Option<TurnHandler>,
    queued_turns: VecDeque<TurnHandler>,
    title_hook: Option<TitleHook>,
}

impl Default for ScriptedAgents {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptedAgents {
    /// They say each prompt back.
    pub fn new() -> Self {
        let silent = Self::silent();
        silent.speak();
        silent
    }

    /// They start, and never answer a prompt.
    pub fn silent() -> Self {
        Self(Arc::new(Mutex::new(Script {
            finished: false,
            running: HashMap::new(),
            history: HashMap::new(),
            attachments: HashMap::new(),
            started: Vec::new(),
            claimed: HashMap::new(),
            capabilities: scripted_capabilities(),
            on_prompt: None,
            queued_turns: VecDeque::new(),
            title_hook: None,
        })))
    }

    /// Has silent ones say each prompt back from now on.
    pub fn speak(&self) {
        self.0.lock().on_prompt.get_or_insert_with(default_prompt_handler);
    }

    pub fn on_prompt<F, Fut>(&self, handler: F)
    where
        F: Fn(AgentTurn) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.0.lock().on_prompt = Some(Arc::new(move |turn| Box::pin(handler(turn))));
    }

    /// Queues a one-shot turn handler consumed in FIFO order ahead of [`on_prompt`](Self::on_prompt).
    pub fn queue_turn<F, Fut>(&self, handler: F)
    where
        F: Fn(AgentTurn) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.0.lock().queued_turns.push_back(Arc::new(move |turn| Box::pin(handler(turn))));
    }

    pub fn set_title_hook(&self, hook: Option<TitleHook>) {
        self.0.lock().title_hook = hook;
    }

    pub fn set_capabilities(&self, capabilities: Capabilities) {
        self.0.lock().capabilities = capabilities;
    }

    pub fn started_specs(&self) -> Vec<AgentSpec> {
        self.0.lock().started.clone()
    }

    pub fn claimed(&self) -> HashMap<RunId, Capabilities> {
        self.0.lock().claimed.clone()
    }

    /// Has the chat's agent start a turn by itself. `false` if none is running, or it's in a turn.
    pub fn own_turn<F, Fut>(&self, session_id: &SessionId, why: OwnTurn, handler: F) -> bool
    where
        F: FnOnce(AgentTurn) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.running(session_id).is_some_and(|run| run.own_turn(EventBody::OwnTurn(why), handler))
    }

    /// Has the chat's agent say this, in a turn or between turns. An `AgentExited` ends it. `false` if none is running.
    pub fn say(&self, session: &SessionId, body: EventBody) -> bool {
        self.running(session).inspect(|run| run.event(body, Vec::new())).is_some()
    }

    /// As [`Self::say`] does.
    pub fn report(&self, session: &SessionId, report: Report) -> bool {
        self.running(session).inspect(|run| run.say(AgentOutput::Report(report))).is_some()
    }

    /// Ends even agents scripted never to answer, including any still starting as the test ends.
    pub fn finish(&self) {
        let running = {
            let mut script = self.0.lock();
            script.finished = true;
            std::mem::take(&mut script.running)
        };
        for run in running.into_values().filter_map(|run| run.upgrade()) {
            run.abandon();
        }
    }

    /// Once the sessions have published everything their agents have said so far.
    pub(crate) async fn published(&self) {
        let runs: Vec<_> = self.0.lock().running.values().filter_map(Weak::upgrade).collect();
        for run in runs {
            run.published().await;
        }
    }

    fn running(&self, session: &SessionId) -> Option<Arc<Run>> {
        self.0.lock().running.get(session).and_then(Weak::upgrade).filter(|run| !run.is_gone())
    }

    pub(super) fn next_turn(&self) -> Option<TurnHandler> {
        let mut script = self.0.lock();
        script.queued_turns.pop_front().or_else(|| script.on_prompt.clone())
    }

    pub(crate) fn placed(&self, path: String, bytes: Vec<u8>) {
        self.0.lock().attachments.insert(path, bytes);
    }

    pub(super) fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.0.lock().attachments.get(path).cloned()
    }

    pub(crate) fn title_for(&self, asked: &TitleFor) -> Option<Result<TitleReply, ApiError>> {
        let hook = self.0.lock().title_hook.clone()?;
        Some(hook(asked))
    }

    pub(super) fn start(&self, launched: Launched) -> Arc<dyn AgentProcess> {
        let mut script = self.0.lock();
        let (session, id) = (launched.spec.session_id.clone(), launched.spec.run);
        let capabilities = script.capabilities.clone();
        script.started.push(launched.spec.clone());
        script.claimed.insert(id, capabilities.clone());
        let history = script.history.entry(session.clone()).or_default().clone();
        let run = Run::start(self.clone(), launched, capabilities, history);
        if script.finished {
            run.abandon();
        } else {
            script.running.insert(session, Arc::downgrade(&run));
        }
        run
    }
}
