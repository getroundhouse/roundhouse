use std::sync::{Arc, Weak};
use std::time::Duration;

use commands::{Sendable, run_commands};
use ingest::run_ingest;
use messages::{Command, Item};
use parking_lot::Mutex;
use progress::Progress;
use protocol::client::ApiError;
use protocol::model::{
    AgentKind, AgentSessionId, ApprovalId, RunId, Seq, Session, SessionId, SessionStatus, SubagentId, WorkspaceId,
};
use protocol::tail::{StreamDelta, Tail};
use tokio::sync::{broadcast, mpsc, oneshot};
use tracing::{Instrument as _, warn};

use super::had_servers::HadServers;
use super::reloading::Reloading;
use super::{ChatSettings, Starting, commands, ingest, limits, messages, progress};
use crate::attachment_files::FileFor;
use crate::error::internal;
use crate::hub::Hub;
use crate::store::SessionLogin;
use crate::worker_link::WorkerLinkId;

const LIVE_CAPACITY: usize = 4096;

#[derive(Clone, Debug)]
pub(crate) enum LiveItem {
    /// The log now reaches `seq`, with an event from the subagent `subagent`, or from the agent itself.
    Appended {
        seq: Seq,
        subagent: Option<SubagentId>,
        /// Whether the event ended a message of another than the one it came from, the agent or a subagent,
        /// as the end of a turn does, which a subscriber following only that one doesn't see.
        ended_others: bool,
    },
    Delta(StreamDelta),
    /// The tail changed by more than a delta says, as when the hub takes what a worker kept of what its agent is
    /// writing, so each subscriber is sent it whole.
    Rewritten,
}

/// `version` puts every change in one order, whichever task made it, so a subscriber can tell what
/// a snapshot already includes.
#[derive(Clone, Debug)]
pub(crate) struct Live {
    pub version: u64,
    pub item: LiveItem,
}

pub(crate) struct Snapshot {
    pub last_seq: Seq,
    pub tail: Tail,
    pub version: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Stopping {
    /// End the turn, and leave the agent running.
    Cancel,
    /// Stop the agent.
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct AgentRun {
    pub(super) link: WorkerLinkId,
    pub(super) run: RunId,
}

/// A session whose agent is still running on a worker this hub has connected to again.
#[derive(Clone)]
pub(crate) struct CarriedOver {
    pub link: WorkerLinkId,
    pub run: RunId,
    pub recorded: Option<(RunId, u64)>,
    /// Prompts the agent hadn't taken when the earlier hub went, which it may take yet.
    pub untaken: Vec<Seq>,
}

impl CarriedOver {
    fn parts(carried: Option<Self>) -> (Option<AgentRun>, Option<(RunId, u64)>, Vec<Seq>) {
        match carried {
            Some(Self { link, run, recorded, untaken }) => (Some(AgentRun { link, run }), recorded, untaken),
            None => (None, None, Vec::new()),
        }
    }
}

pub(super) struct LiveState {
    pub(super) last_seq: Seq,
    /// The session's progress as its record has it, which only recording an event changes.
    pub(super) progress: Progress,
    pub(super) tail: Tail,
    pub(super) version: u64,
    /// What the prompt cache holds as the session last heard, which starts as the hub last told it.
    pub(super) prompt_cache: super::cache::CacheHeld,
    /// Learnt as it launches, for filing what it hears.
    pub(super) hearing: Option<(RunId, limits::Hearing)>,
    /// Events from any other run are leftovers from one that has been replaced: they go in the log, but don't speak
    /// for the session, and its deltas are dropped.
    pub(super) agent: Option<AgentRun>,
    pub(super) recorded: Option<(RunId, u64)>,
    /// How many waits for the agent to pick up again have begun, so a timer ends only its wait.
    pub(super) pickup_waits: u64,
    pub(super) agent_opened: bool,
    pub(super) agent_session_id: Option<AgentSessionId>,
    pub(super) capabilities: Option<protocol::model::RunCapabilities>,
    pub(super) settings: ChatSettings,
    /// `NoneYet` until a launch is handed a login, or its worker says whose the ambient login an agent of it runs
    /// under is.
    pub(super) login: SessionLogin,
    pub(super) closed_at_ms: Option<i64>,
    /// With the device that has the conversation while conversation mode is on.
    pub(super) interaction: protocol::model::Interaction,
    pub(super) reading_out: super::reading_out::ReadingOut,
    pub(super) had_servers: Option<HadServers>,
    pub(super) reloading: Option<Reloading>,
    pub(super) mode_told: Option<(RunId, protocol::model::InteractionMode)>,
    /// Oldest first. Only this hub has them, so a hub that goes before the turn ends loses them, and they stay
    /// untaken.
    pub(super) after_the_turn: Vec<Sendable>,
    /// The newest prompt handed over, or being handed over, to the agent, as were the untaken ones before it. The
    /// untaken ones past it are still in the line, so they start no turn. It starts as what was recorded before the
    /// session was made, which the worker's report of what it holds then settles.
    pub(super) handed_through: Option<Seq>,
    /// The first thing the agent is told once the worker can be reached. A stop is a cancel and more, so it stays one.
    pub(super) pending_stop: Option<Stopping>,
    pub(super) project_changes: std::collections::HashMap<ApprovalId, oneshot::Sender<bool>>,
    /// Send once on reconnect, even if the worker still reports the request as pending.
    pub(super) kept_answers: std::collections::BTreeSet<ApprovalId>,
    /// Keep the large buffer only while someone is subscribed.
    pub(super) live: Option<broadcast::Sender<Live>>,
}

pub(crate) struct LiveSession {
    pub id: SessionId,
    pub workspace_id: WorkspaceId,
    pub(super) agent: AgentKind,
    /// Whether a failed setup has been mentioned, so it's mentioned once rather than on every prompt.
    pub(super) warned_about_setup: std::sync::atomic::AtomicBool,
    pub(super) hub: Weak<Hub>,
    /// Copied as the session starts, since it holds the hub weakly.
    pub(super) picks_up_within: Duration,
    pub(super) commands: mpsc::Sender<Command>,
    pub(super) outgoing: mpsc::UnboundedSender<commands::Outgoing>,
    /// Stops the tasks that wait on the worker.
    pub(super) ended: tokio::sync::watch::Sender<bool>,
    /// A stop withdraws goal controls still waiting for setup or their place in delivery.
    pub(crate) stops: tokio::sync::watch::Sender<()>,
    /// Held while the delivery task hands a prompt to the agent, so a stop that takes back the prompts not yet handed
    /// over waits for the one being handed, and finds the rest still waiting.
    pub(super) handing: tokio::sync::Mutex<()>,
    pub(super) ingest: mpsc::Sender<Item>,
    pub(super) state: Mutex<LiveState>,
    /// Held while the session's record changes and is announced, so the feed hears each copy in the order they were
    /// made. A check of the live state that has to agree with what a client can read is made under it too, since the
    /// store has each event before the live state takes it in.
    pub(super) recording: tokio::sync::Mutex<()>,
    /// Held while a queued prompt is sent, and while the queue changes, so a change can't land between reading the
    /// prompt and taking it out of the queue, and be lost.
    pub(super) queue_lock: tokio::sync::Mutex<()>,
    /// Held while the model, mode or effort is being changed, and while an agent is being started with them,
    /// so a change can't fall between the two and reach neither, and to keep an agent from starting meanwhile.
    pub(super) configuring: tokio::sync::Mutex<()>,
    /// Held while the reply being read out changes, or one is settled, so a place can't land after its reply's end.
    pub(super) settling: tokio::sync::Mutex<()>,
}

/// Callers hold the lock, so the order items are sent in matches `version`.
pub(super) fn publish(state: &mut LiveState, item: LiveItem) {
    state.version += 1;
    let version = state.version;
    if let Some(live) = &state.live
        && live.send(Live { version, item }).is_err()
    {
        // The last subscriber has gone.
        state.live = None;
    }
}

impl LiveSession {
    /// `carried` is what it carries on with from an earlier hub, if its agent is still running.
    pub(crate) fn start(hub: &Arc<Hub>, starting: Starting, carried: Option<CarriedOver>) -> Arc<Self> {
        let (session, agent, has_queue) = Self::build(hub, starting, carried);
        if let Some(agent) = agent {
            session.carried_on(agent.run);
        }
        // A queue the last hub left ready to send.
        if has_queue && session.ready_for_queue() {
            session.wake_queue();
        }
        session
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn seed_started(
        hub: &Arc<Hub>,
        starting: Starting,
        carried: Option<CarriedOver>,
        tail: Option<Tail>,
    ) -> Arc<Self> {
        let account = starting.stored.session.account.clone();
        let (session, agent, _) = Self::build(hub, starting, carried);
        let mut state = session.state.lock();
        if let Some(agent) = agent {
            state.hearing = Some((agent.run, super::limits::Hearing::Known(account)));
        }
        if let Some(mut tail) = tail {
            state.reading_out.seed_speaking(tail.speaking.take());
            state.tail = tail;
        }
        drop(state);
        session
    }

    fn build(hub: &Arc<Hub>, starting: Starting, carried: Option<CarriedOver>) -> (Arc<Self>, Option<AgentRun>, bool) {
        let Starting { stored, open_approvals, failing } = starting;
        let has_queue = !stored.session.queued.is_empty();
        let (agent, recorded, untaken) = CarriedOver::parts(carried);
        // The agent still running is the one that asked whatever is open, and runs on what it runs in the background.
        let asked_by = agent.map(|agent| agent.run);
        // What's in the background is as the record lists it: the agent's work if an agent carries on, or else only a
        // wait, which outlives it.
        let progress = Progress::recorded(&stored.session, &open_approvals, asked_by, untaken, failing);
        let (commands_tx, commands_rx) = mpsc::channel(64);
        let (ingest_tx, ingest_rx) = mpsc::channel(1024);
        let (outgoing_tx, outgoing_rx) = mpsc::unbounded_channel();
        let session = Arc::new(LiveSession {
            id: stored.session.id.clone(),
            workspace_id: stored.session.workspace_id.clone(),
            agent: stored.session.agent,
            warned_about_setup: std::sync::atomic::AtomicBool::new(false),
            hub: Arc::downgrade(hub),
            picks_up_within: hub.timers.picks_up_within,
            commands: commands_tx,
            outgoing: outgoing_tx,
            ended: tokio::sync::watch::channel(false).0,
            stops: tokio::sync::watch::channel(()).0,
            handing: tokio::sync::Mutex::new(()),
            ingest: ingest_tx,
            state: Mutex::new(LiveState {
                last_seq: stored.session.last_seq,
                progress,
                tail: Tail::default(),
                version: 0,
                prompt_cache: super::cache::CacheHeld::told_of(hub, &stored.session),
                hearing: None,
                agent,
                recorded,
                pickup_waits: 0,
                agent_opened: stored.agent_opened,
                agent_session_id: stored.agent_session_id,
                capabilities: stored.session.agent_capabilities.clone(),
                settings: ChatSettings::of(&stored.session),
                login: SessionLogin::of_record(&stored.session),
                closed_at_ms: stored.session.closed_at_ms,
                interaction: stored.session.interaction.clone(),
                reading_out: super::reading_out::ReadingOut::default(),
                had_servers: agent.map(|agent| HadServers::not_known(agent.run)),
                reloading: None,
                mode_told: None,
                after_the_turn: Vec::new(),
                handed_through: Some(stored.session.last_seq),
                pending_stop: None,
                project_changes: std::collections::HashMap::new(),
                kept_answers: std::collections::BTreeSet::new(),
                live: None,
            }),
            recording: tokio::sync::Mutex::new(()),
            queue_lock: tokio::sync::Mutex::new(()),
            configuring: tokio::sync::Mutex::new(()),
            settling: tokio::sync::Mutex::new(()),
        });
        session.spawn_tasks(commands_rx, outgoing_rx, ingest_rx);
        (session, agent, has_queue)
    }

    fn spawn_tasks(
        self: &Arc<Self>,
        commands: mpsc::Receiver<Command>,
        outgoing: mpsc::UnboundedReceiver<commands::Outgoing>,
        ingest: mpsc::Receiver<Item>,
    ) {
        tokio::spawn(run_commands(self.clone(), commands).instrument(self.span()));
        tokio::spawn(commands::run_delivery(self.clone(), outgoing).instrument(self.span()));
        tokio::spawn(run_ingest(self.clone(), ingest).instrument(self.span()));
    }

    pub(super) async fn until_ended(&self) {
        let _ = self.ended.subscribe().wait_for(|ended| *ended).await;
    }

    pub(super) fn hub(&self) -> Result<Arc<Hub>, ApiError> {
        self.hub.upgrade().ok_or_else(|| internal("the hub is shutting down"))
    }

    pub(crate) async fn command(&self, command: Command) -> Result<(), ApiError> {
        self.commands.send(command).await.map_err(|_| internal("the session has stopped"))
    }

    /// Its two tasks each hold it, and so does everyone following it, so both tasks stop, and every follower does once
    /// what it waits on is gone.
    pub(crate) async fn end(&self) {
        self.ended.send_replace(true);
        self.state.lock().live = None;
        let _ = self.command(Command::End).await;
        self.send_item(Item::End).await;
    }

    pub(crate) async fn send_item(&self, item: Item) {
        if self.ingest.send(item).await.is_err() {
            warn!(name: "session.output_dropped", session_id = %self.id, "Dropped worker output for a stopped session");
        }
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Live> {
        let mut state = self.state.lock();
        state.live.get_or_insert_with(|| broadcast::channel(LIVE_CAPACITY).0).subscribe()
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        let state = self.state.lock();
        // What's read out comes from the device rather than the agent, so it's kept apart from what the agent writes.
        let tail = Tail { speaking: state.reading_out.speaking(), ..state.tail.clone() };
        Snapshot { last_seq: state.last_seq, tail, version: state.version }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn note_seeded_event(&self, seq: Seq, subagent: Option<SubagentId>) {
        let mut state = self.state.lock();
        state.last_seq = state.last_seq.max(seq);
        publish(&mut state, LiveItem::Appended { seq, subagent, ended_others: false });
    }

    pub(crate) fn status(&self) -> SessionStatus {
        self.state.lock().progress.status
    }

    pub(crate) fn agent(&self) -> AgentKind {
        self.agent
    }

    pub(crate) fn agent_running(&self) -> bool {
        self.state.lock().agent.is_some()
    }

    pub(crate) async fn close(&self) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        let closed_at = hub.now_ms();
        let id = self.id.clone();
        let told = {
            // An agent being started right now either finishes first, and is stopped below, or sees this.
            let starts = self.configuring.lock().await;
            let (let_go_of, told) = hub.committing(move |store| store.set_session_closed(&id, Some(closed_at))).await?;
            self.state.lock().closed_at_ms = Some(closed_at);
            // Closing it ended its waits, whose records keep what they last read from now, and which may have been
            // keeping the machine awake.
            hub.wait_reads_settled().await;
            hub.work_changed();
            hub.let_go_of_bytes(&FileFor::Session(self.id.clone()), &let_go_of).await;
            // Closing it ended its waits. It's closed whether or not they come off its list.
            if let Err(e) = self.unlist_waits_holding(&starts).await {
                warn!(
                    name: "session.waits_not_cleared",
                    session_id = %self.id,
                    error = %e,
                    "Couldn't take a closed chat's waits off its list"
                );
            }
            told
        };
        // Past anything in the queue, so a prompt waiting on setup can't outlive this. It's closed whether
        // or not the agent stopped cleanly, so everyone hears that first.
        let stopped = self.stop_after_close(&hub).await;
        let announced = self.announce(&hub).await;
        hub.after_judging(told).await;
        stopped?;
        announced
    }

    pub(crate) async fn reopen(&self) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        let id = self.id.clone();
        hub.committing(move |store| store.set_session_closed(&id, None)).await?;
        self.state.lock().closed_at_ms = None;
        self.announce(&hub).await
    }

    pub(super) fn is_closed(&self) -> bool {
        !self.state.lock().is_open()
    }
}

impl LiveState {
    pub(super) fn is_open(&self) -> bool {
        self.closed_at_ms.is_none()
    }
}
