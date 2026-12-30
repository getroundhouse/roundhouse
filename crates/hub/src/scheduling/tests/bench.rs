use std::sync::Arc;

pub(super) use hub_scheduling::testing::{
    another_agent, busy, claude, codex, idle, run, running, starting, submission,
};
use protocol::capability::conversation::{HistoryItem, Start};
use protocol::client::chat_controls::{ChatControlState, Waiting};
use protocol::event::TurnOutcome;
use protocol::model::{AgentDescription, RunId, StoppedBy};
use protocol::prompt::ModelSelection;
use protocol::worker::executions::{
    AgentRun, EndRunOutcome, Execution, Intent, OpenedConversation, PromptDelivery, PromptFailure, RunExit,
    StopRequest, TurnEnd, TurnId, WorkerEvent,
};
use test_worker::{Commanded, ExecutionCommand, ExecutionsLink, ScriptedExecutions};
use tokio::sync::oneshot;
use waiting::task::for_signal;

use super::super::{Attempt, Disposition, Ending, Lost, SavedSchedule, SchedulerHandle, Schedulers, Timing};
use crate::store::tests::store_with_chat;
use crate::store::{AddedBy, Store};
use crate::worker_link::WorkerLinkId;

/// One chat, `s`, with the hub's own store and scheduler, and a scripted worker.
pub(super) struct Bench {
    pub(super) store: Arc<Store>,
    pub(super) worker: ScriptedExecutions,
    pub(super) chat: SchedulerHandle,
    pub(super) owners: Schedulers,
    link: Option<(ExecutionsLink, oneshot::Receiver<Lost>)>,
    /// The latest, even once it's lost.
    pub(super) connection: Option<WorkerLinkId>,
    agents: Arc<[AgentDescription]>,
    dir: tempfile::TempDir,
}

impl Bench {
    /// The hub has yet to reach the worker, which has no agent running.
    pub(super) async fn offline() -> Self {
        Self::offline_with([claude(), codex()]).await
    }

    pub(super) async fn offline_with(agents: [AgentDescription; 2]) -> Self {
        let agents = Arc::from(agents);
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(store_with_chat(dir.path()));
        let owners = Schedulers::default();
        let chat = owners.open(&store, &"s".into(), || Arc::clone(&agents)).await.unwrap();
        let worker = ScriptedExecutions::default();
        let bench = Self { store, worker, chat, owners, link: None, connection: None, agents, dir };
        bench.runs(Execution::without_an_agent());
        bench
    }

    /// The hub knows no agent is running.
    pub(super) async fn new() -> Self {
        let mut bench = Self::offline().await;
        bench.connect().await;
        bench.caught_up().await;
        bench
    }

    /// `a` has started a turn, which takes more prompts.
    pub(super) async fn running_a() -> Self {
        let mut bench = Self::new().await;
        bench.send_to_worker("a").await;
        bench.runs(running());
        bench.accepts("a");
        bench.settled().await;
        bench
    }

    pub(super) async fn connect(&mut self) {
        self.connect_as(WorkerLinkId::next()).await;
    }

    pub(super) async fn connect_as(&mut self, id: WorkerLinkId) {
        let link = self.worker.connect();
        let lost = self.chat.connect_on(id, link.client()).await.unwrap();
        self.link = Some((link, lost));
        self.connection = Some(id);
    }

    /// Returns once the hub has noticed and says so.
    pub(super) async fn disconnect(&mut self) -> Lost {
        let (link, lost) = self.link.take().unwrap();
        drop(link);
        let lost = for_signal("the hub to lose its worker", lost).await.unwrap();
        self.settled_offline().await;
        lost
    }

    pub(super) async fn lost(&mut self) -> Lost {
        let (_link, lost) = self.link.as_mut().unwrap();
        let lost = for_signal("the hub to give up its connection", lost).await.unwrap();
        // The owner signals loss before publishing the disconnected state to readers.
        self.settled_offline().await;
        lost
    }

    /// Ends the hub's part and starts it again from its database.
    pub(super) async fn restart_the_hub(self) -> Self {
        let Self { store, worker, chat, owners, link, connection, agents, dir } = self;
        drop((chat, link));
        for_signal("the owner to end", owners.finish()).await;
        drop(owners);
        drop(store);
        let store = Arc::new(Store::open(&dir.path().join("hub.db"), &dir.path().join("backups")).unwrap());
        let owners = Schedulers::default();
        let chat = owners.open(&store, &"s".into(), || Arc::clone(&agents)).await.unwrap();
        Self { store, worker, chat, owners, link: None, connection, agents, dir }
    }

    pub(super) async fn send(&self, id: &str) {
        self.chat.submit(submission(id, Timing::Now)).await.unwrap();
    }

    /// Send now and check that this is the next delivery the worker receives.
    pub(super) async fn send_to_worker(&mut self, id: &str) {
        self.send(id).await;
        self.start_of(id).await;
    }

    pub(super) async fn wait_for_file(&self, id: &str) {
        let shot = protocol::fixtures::image("shot");
        self.store.add_attachment(&"s".into(), &shot, AddedBy::Client).unwrap();
        let mut sent = submission(id, Timing::Now);
        sent.prompt.files = vec![shot.id];
        self.chat.submit(sent).await.unwrap();
        self.settled().await;
        assert_eq!(self.saved_queue(), [pending(id)]);
        assert_eq!(self.controls().delivery.waiting, Some(Waiting::Files));
    }

    pub(super) async fn queue(&self, id: &str) {
        self.chat.submit(submission(id, Timing::Later)).await.unwrap();
    }

    /// For another agent than its runs are of.
    pub(super) async fn submit_elsewhere(&self, id: &str, timing: Timing) {
        self.submit_with(another_agent(), id, timing).await;
    }

    pub(super) async fn submit_with(&self, selection: ModelSelection, id: &str, timing: Timing) {
        let mut chosen = submission(id, timing);
        chosen.prompt = chosen.prompt.with_selection(selection);
        self.chat.submit(chosen).await.unwrap();
    }

    /// As the hub does once nothing else keeps the prompt from going, with the selection it was submitted with.
    pub(super) async fn prepared(&self, prompt: &str) {
        let queue = self.saved().queue;
        let selection = queue.into_iter().find(|waiting| waiting.id == prompt.into()).unwrap().prompt.selection;
        self.chat.prepared(prompt.into(), *selection.unwrap()).await.unwrap();
    }

    pub(super) fn says(&self, body: protocol::event::EventBody) {
        let said = Box::new(protocol::worker::executions::Said { body, timing: None, raw: None, files: Vec::new() });
        self.report(WorkerEvent::Said { run: RunId::new(1), said });
    }

    pub(super) fn log_of_b(&self) -> Vec<String> {
        self.log().into_iter().filter(|line| line.starts_with("b ")).collect()
    }

    pub(super) fn report(&self, event: WorkerEvent) {
        self.worker.publish(&"s".into(), event);
    }

    pub(super) fn runs(&self, execution: Execution) {
        self.report(WorkerEvent::ExecutionChanged(Box::new(execution)));
    }

    pub(super) fn accepts(&self, prompt: &str) {
        self.accepts_on(1, prompt);
    }

    pub(super) fn accepts_on(&self, run: u64, prompt: &str) {
        self.report(WorkerEvent::PromptAccepted { prompt: prompt.into(), run: RunId::new(run) });
    }

    /// As the agent's `AgentInit` says it.
    pub(super) fn opens(&self, run: u64, conversation: &str) {
        self.report(opened(run, conversation, false));
    }

    pub(super) fn blocks(&self, prompt: &str) {
        self.report(WorkerEvent::PromptBlocked { prompt: prompt.into() });
    }

    pub(super) fn fails(&self, prompt: &str, failure: PromptFailure) {
        self.report(WorkerEvent::PromptFailed { prompt: prompt.into(), failure });
    }

    pub(super) fn turn_ends(&self, outcome: TurnOutcome) {
        self.turn_ends_on(1, 1, outcome);
    }

    pub(super) fn turn_ends_on(&self, run: u64, number: u64, outcome: TurnOutcome) {
        let errors = if outcome == TurnOutcome::Error { vec!["usage limit".into()] } else { vec![] };
        self.report(WorkerEvent::TurnEnded {
            turn: TurnId { run: RunId::new(run), number },
            end: Box::new(turn_end(outcome, errors)),
        });
    }

    pub(super) fn ends_its_turn(&self, number: u64) {
        self.turn_ends_on(1, number, TurnOutcome::Success);
        self.runs(idle());
    }

    /// By itself.
    pub(super) fn exits(&self, during_a_turn: bool) {
        self.exits_on(1, during_a_turn);
    }

    pub(super) fn exits_on(&self, run: u64, during_a_turn: bool) {
        let exit = RunExit { code: Some(1), ..RunExit::default() };
        self.report(WorkerEvent::RunExited { run: RunId::new(run), requested: false, during_a_turn, exit });
    }

    /// As the worker ends it between turns.
    pub(super) fn agent_goes(&self, run: u64) {
        let (run, exit) = (RunId::new(run), RunExit::default());
        self.report(WorkerEvent::RunExited { run, requested: true, during_a_turn: false, exit });
        self.runs(Execution::without_an_agent());
    }

    pub(super) async fn lose_the_worker(&mut self) {
        self.disconnect().await;
        self.worker.restart();
        self.runs(Execution::without_an_agent());
        self.connect().await;
    }

    /// Returns once the hub has recorded all the worker reported and decided what to do about it.
    pub(super) async fn caught_up(&self) -> ChatControlState {
        let mut work = self.owners.observe_work(&"s".into()).unwrap();
        for_signal("the hub to catch up", work.wait_for(|work| work.fresh)).await.unwrap();
        // The replay can be current before the scheduler decides what it means for an uncertain handoff.
        self.settled().await;
        self.controls()
    }

    pub(super) async fn settled(&self) {
        for_signal("the hub to record it all", self.worker.recorded()).await;
        for_signal("the hub to decide", self.chat.reconsider()).await.unwrap();
    }

    /// For a hub with no worker to hear from.
    pub(super) async fn settled_offline(&self) {
        for_signal("the hub to decide", self.chat.reconsider()).await.unwrap();
    }

    pub(super) async fn commanded(&mut self) -> Commanded {
        for_signal("a command to reach the worker", self.worker.commanded()).await
    }

    /// The worker replies at once.
    pub(super) async fn delivery(&mut self) -> PromptDelivery {
        delivery_in(&self.commanded().await)
    }

    pub(super) async fn next_is(&mut self, prompt: &str, intent: Intent) -> PromptDelivery {
        let delivery = self.delivery().await;
        assert_eq!((delivery.id.as_str(), delivery.intent), (prompt, intent));
        delivery
    }

    /// What the next prompt to reach the worker says a launch is to open.
    pub(super) async fn start_of(&mut self, prompt: &str) -> Start {
        let delivery = self.delivery().await;
        assert_eq!(delivery.id.as_str(), prompt);
        delivery.opening.start
    }

    pub(super) async fn request_stop(&mut self) {
        self.chat.stop(StoppedBy::Person).await.unwrap();
        self.told_to_stop().await;
    }

    pub(super) async fn told_to_stop(&mut self) {
        assert_eq!(self.commanded().await.command, ExecutionCommand::Stop(StopRequest::Work));
    }

    pub(super) async fn told_to_end_if_idle(&mut self, run: u64) {
        assert_eq!(self.commanded().await.command, ExecutionCommand::Stop(StopRequest::IfIdle(RunId::new(run))));
    }

    pub(super) async fn end_idle(&mut self, run: u64) {
        self.told_to_end_if_idle(run).await;
        self.agent_goes(run);
        self.report(WorkerEvent::EndRunCompleted { run: RunId::new(run), outcome: EndRunOutcome::Gone });
    }

    pub(super) fn saved(&self) -> SavedSchedule {
        self.store.saved_schedule(&"s".into()).unwrap()
    }

    /// Those not settled yet, as the hub has saved them.
    pub(super) fn saved_queue(&self) -> Vec<(String, Disposition, Intent)> {
        let queue = self.saved().queue.into_iter();
        queue.map(|prompt| (prompt.id.to_string(), prompt.disposition, prompt.intent)).collect()
    }

    pub(super) fn disposition(&self, prompt: &str) -> Disposition {
        self.store.scheduled_prompt(&"s".into(), &prompt.into()).unwrap().disposition
    }
}

pub(super) fn running_turn(turn: u64) -> Execution {
    Execution { foreground: protocol::worker::executions::Foreground::Running { turn }, ..running() }
}

pub(super) fn delivery_in(commanded: &Commanded) -> PromptDelivery {
    let ExecutionCommand::Deliver(delivery) = &commanded.command else { panic!("not a delivery: {commanded:?}") };
    (**delivery).clone()
}

pub(super) fn withdrawn(attempt: Attempt) -> Disposition {
    Disposition::Ended { how: Ending::Withdrawn(attempt) }
}

pub(super) fn queued(id: &str) -> (String, Disposition, Intent) {
    (id.into(), Disposition::Queued, Intent::SeparateTurn)
}

pub(super) fn pending(id: &str) -> (String, Disposition, Intent) {
    (id.into(), Disposition::Pending, Intent::Immediate)
}

pub(super) fn promoted(id: &str) -> (String, Disposition, Intent) {
    (id.into(), Disposition::Pending, Intent::SeparateTurn)
}

pub(super) fn opened(run: u64, conversation: &str, recovered: bool) -> WorkerEvent {
    let opened = OpenedConversation { id: Some(conversation.into()), recovered, ..OpenedConversation::default() };
    WorkerEvent::ConversationOpened { run: RunId::new(run), opened: Box::new(opened) }
}

pub(super) fn turn_end(outcome: TurnOutcome, errors: Vec<String>) -> TurnEnd {
    TurnEnd {
        outcome,
        errors,
        result: None,
        duration_ms: None,
        cost_usd: None,
        num_turns: None,
        models: Vec::new(),
        tokens: None,
        only_compacted: false,
        request_failed: false,
    }
}

/// The `id`th run, of the agent in `selection`.
pub(super) fn on(id: u64, selection: &ModelSelection, execution: Execution) -> Execution {
    let run = execution.run.map(|run| AgentRun { id: RunId::new(id), selection: selection.clone(), ..run });
    Execution { run, ..execution }
}

impl Bench {
    pub(super) fn history(&self, prompts: &[&str]) -> Vec<HistoryItem> {
        prompts
            .iter()
            .map(|id| {
                let at = self.store.submitted(&"s".into(), &(*id).into()).unwrap().unwrap().at.unwrap();
                HistoryItem::User { text: format!("[prompt {}]\ndo {id}", at.get()) }
            })
            .collect()
    }
}
