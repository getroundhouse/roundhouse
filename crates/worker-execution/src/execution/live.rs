//! What the agent is writing now, for whoever is watching. Nothing here is kept, and nothing waits for it.

use parking_lot::Mutex;
use protocol::model::RunId;
use protocol::tail::{StreamDelta, Tail};
use protocol::worker::executions::{LiveChange, LiveOutput, LiveUpdate, WorkerEvent};
use rrpc::{Change, Context, Error, Feed};
use tokio::sync::broadcast;

/// A watch this far behind starts again from a snapshot.
const BEHIND: usize = 256;

pub(super) struct Live {
    now: Mutex<Now>,
    updates: broadcast::Sender<(LiveUpdate, u64)>,
}

#[derive(Default)]
struct Now {
    run: Option<RunId>,
    tail: Tail,
    /// The last event published.
    through: u64,
}

impl Live {
    pub(super) fn new() -> Self {
        Self { now: Mutex::default(), updates: broadcast::channel(BEHIND).0 }
    }

    pub(super) fn changed(&self, run: RunId, change: LiveChange) {
        let mut now = self.now.lock();
        let now = &mut *now;
        now.run = Some(run);
        let change = match change {
            LiveChange::Wrote(delta) => {
                let delta = StreamDelta { run: Some(run), ..delta };
                now.tail.apply(&delta);
                LiveChange::Wrote(delta)
            }
            LiveChange::Retrying(retrying) => {
                now.tail.retrying(run, retrying);
                LiveChange::Retrying(retrying)
            }
            LiveChange::Covering(line) => {
                now.tail.covering(run, line.clone());
                LiveChange::Covering(line)
            }
            LiveChange::Covered(wait) => {
                now.tail.covered(run, wait);
                LiveChange::Covered(wait)
            }
        };
        // With nobody watching, the next watch starts from the snapshot.
        let _ = self.updates.send((LiveUpdate { run, change }, now.through));
    }

    /// The log now has this, so what it finishes isn't being written any more.
    pub(super) fn published(&self, event: &WorkerEvent, through: u64) {
        let mut now = self.now.lock();
        now.through = through;
        match event {
            WorkerEvent::Said { run, said } => now.tail.on_agent_event(*run, &said.body),
            WorkerEvent::TurnEnded { turn, .. } => now.tail.turn_ended(Some(turn.run)),
            WorkerEvent::RunExited { run, .. } => now.tail.agent_exited(Some(*run)),
            WorkerEvent::ExecutionChanged(execution) => {
                now.run = execution.run.as_ref().map(|run| run.id);
                if now.run.is_none() {
                    now.tail = Tail::default();
                }
            }
            WorkerEvent::PromptAccepted { .. }
            | WorkerEvent::PromptBlocked { .. }
            | WorkerEvent::PromptFailed { .. }
            | WorkerEvent::Stopped
            | WorkerEvent::StopFailed { .. }
            | WorkerEvent::ConversationOpened { .. }
            | WorkerEvent::Outstanding { .. }
            | WorkerEvent::GoalChanged { .. }
            | WorkerEvent::OutputLost
            | WorkerEvent::EndRunCompleted { .. }
            | WorkerEvent::ControlCompleted { .. }
            | WorkerEvent::Reported { .. } => {}
        }
    }

    pub(super) fn open(&self, cx: &Context) -> Feed<LiveOutput, LiveUpdate> {
        let now = self.now.lock();
        let updates = self.updates.subscribe();
        let Tail { messages, retrying, covering, .. } = now.tail.clone();
        let output = LiveOutput { run: now.run, messages, retrying, covering: covering.map(|covering| *covering) };
        let feed = Feed::new(output, now.through);
        if !cx.watching() {
            return feed;
        }
        feed.follow(Updates(updates))
    }
}

struct Updates(broadcast::Receiver<(LiveUpdate, u64)>);

impl rrpc::FeedSource<LiveUpdate> for Updates {
    async fn next(&mut self) -> rrpc::Result<Change<LiveUpdate>> {
        let (value, through) = self.0.recv().await.map_err(|why| match why {
            broadcast::error::RecvError::Lagged(_) => Error::Lagged,
            broadcast::error::RecvError::Closed => Error::Unavailable,
        })?;
        Ok(Change::Value { value, through })
    }
}
