use std::sync::{Arc, Weak};
use std::time::Duration;

use commands::{Sendable, run_commands};
use ingest::run_ingest;
use messages::{Command, Item};
use parking_lot::Mutex;
use progress::Progress;
use protocol::client::ApiError;
use protocol::model::{AgentKind, ApprovalId, RunId, Seq, SessionId, SessionStatus, SubagentId, WorkspaceId};
use protocol::tail::{StreamDelta, Tail};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tracing::{Instrument as _, warn};

use super::execution::Execution;
use super::had_servers::HadServers;
use super::reloading::Reloading;
use super::{Starting, commands, ingest, limits, messages, progress};
use crate::error::internal;
use crate::hub::Hub;
use crate::worker_link::WorkerLinkId;

const LIVE_CAPACITY: usize = 4096;

#[derive(Clone, Debug)]
pub(crate) enum LiveItem {
    Appended {
        seq: Seq,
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
    pub(super) execution: Execution,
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
    pub(super) capabilities: Option<protocol::model::RunCapabilities>,
    pub(super) closed_at_ms: Option<i64>,
    /// The last event recorded as the chat was last closed, until the delivery task carries that close out, as
    /// [`LiveSession::carry_out_close`] says. Only this hub has it: one that starts takes everything recorded before
    /// it as handed over already.
    pub(super) closing: Option<Seq>,
    /// The run its worker said it stopped as the chat closed, whose exit wasn't recorded in time. While it's the
    /// chat's agent yet, nothing is asked of it, as [`LiveSession::stopped_agent_has_gone`] says.
    pub(super) exit_unheard: Option<RunId>,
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
    /// Readers that sample current writing need only a wake, even after a burst of deltas.
    transcript: watch::Sender<()>,
    /// Keep the large buffer only while someone is subscribed.
    pub(super) live: Option<broadcast::Sender<Live>>,
    #[cfg(test)]
    pub(super) waiting_for_exit: bool,
}

pub(crate) struct LiveSession {
    pub id: SessionId,
    pub workspace_id: WorkspaceId,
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
    pub(super) gaps: Mutex<std::collections::BTreeSet<RunId>>,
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
    let _ = state.transcript.send(());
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
            warned_about_setup: std::sync::atomic::AtomicBool::new(false),
            hub: Arc::downgrade(hub),
            picks_up_within: hub.timers.picks_up_within,
            commands: commands_tx,
            outgoing: outgoing_tx,
            ended: tokio::sync::watch::channel(false).0,
            stops: tokio::sync::watch::channel(()).0,
            handing: tokio::sync::Mutex::new(()),
            ingest: ingest_tx,
            gaps: Mutex::default(),
            state: Mutex::new(LiveState {
                execution: Execution::recorded(&stored.session, stored.agent_session_id),
                last_seq: stored.session.last_seq,
                progress,
                tail: Tail::default(),
                version: 0,
                prompt_cache: super::cache::CacheHeld::told_of(hub, &stored.session),
                hearing: None,
                agent,
                recorded,
                pickup_waits: 0,
                capabilities: stored.session.agent_capabilities.clone(),
                closed_at_ms: stored.session.closed_at_ms,
                closing: None,
                exit_unheard: None,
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
                transcript: watch::channel(()).0,
                live: None,
                #[cfg(test)]
                waiting_for_exit: false,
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

    pub(crate) async fn until_ended(&self) {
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

    pub(crate) fn transcript_changes(&self) -> watch::Receiver<()> {
        self.state.lock().transcript.subscribe()
    }

    pub(crate) fn last_seq(&self) -> Seq {
        self.state.lock().last_seq
    }

    pub(crate) fn writing(&self, child: Option<&SubagentId>, messages: bool) -> (Seq, Tail) {
        let state = self.state.lock();
        let mut tail = if messages { state.tail.of(child) } else { Tail::default() };
        if child.is_none() {
            tail.in_background.clone_from(&state.tail.in_background);
            if !messages {
                tail.compacting.clone_from(&state.tail.compacting);
                tail.covering.clone_from(&state.tail.covering);
                tail.retrying = state.tail.retrying;
            }
            tail.speaking = state.reading_out.speaking();
        }
        (state.last_seq, tail)
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        let state = self.state.lock();
        // What's read out comes from the device rather than the agent, so it's kept apart from what the agent writes.
        let tail = Tail { speaking: state.reading_out.speaking(), ..state.tail.clone() };
        Snapshot { last_seq: state.last_seq, tail, version: state.version }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn note_seeded_event(&self, seq: Seq) {
        let mut state = self.state.lock();
        state.last_seq = state.last_seq.max(seq);
        publish(&mut state, LiveItem::Appended { seq });
    }

    pub(crate) fn status(&self) -> SessionStatus {
        self.state.lock().progress.status
    }

    pub(crate) fn agent(&self) -> AgentKind {
        self.state.lock().execution.conversation.agent
    }

    pub(crate) fn agent_running(&self) -> bool {
        self.state.lock().agent.is_some()
    }

    pub(crate) fn runs_on(&self, link: WorkerLinkId, run: RunId) -> bool {
        let state = self.state.lock();
        state.is_open() && state.agent == Some(AgentRun { link, run })
    }

    pub(super) fn is_closed(&self) -> bool {
        !self.state.lock().is_open()
    }

    pub(super) fn closed_since_asked(&self) -> bool {
        self.state.lock().closed_since_asked()
    }
}

impl LiveState {
    pub(super) fn is_open(&self) -> bool {
        self.closed_at_ms.is_none()
    }

    /// Whether what the delivery task is carrying out was asked before the chat closed, which withdrew it: the chat
    /// is closed, or was, and the task has yet to carry that close out, though the chat may be open again.
    pub(super) fn closed_since_asked(&self) -> bool {
        !self.is_open() || self.closing.is_some()
    }
}
