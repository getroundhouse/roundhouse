use std::sync::Arc;

use parking_lot::Mutex;
use protocol::attachment::NewAttachment;
use protocol::model::SessionId;
use protocol::worker::sessions::{ControlOutcome, EndRunOutcome, PromptFailure, SessionsService, WorkerEvent};
use rrpc::{Context, Cursor, Error, EventFeed, Topic};
use rrpc_runtime::{Limits, Publishers};
use tracing::error;

use super::files::Files;
use super::lane::{Lane, Takes};
use super::live::Live;

// The same log holds the warning, an outstanding prompt and its answer, an exit, idle and the Stop result.
// Once the gap starts, the agent cannot add more ordinary output.
const BYTES: usize = 8 << 20;
const RESERVE: usize = 64 << 10;

pub(super) struct Reports {
    session: SessionId,
    lane: Arc<Lane>,
    events: Publishers,
    published: Mutex<Published>,
    pub(super) live: Live,
    pub(super) files: Arc<Mutex<Files>>,
}

#[derive(Default)]
struct Published {
    connection: u64,
    observation: Option<(Cursor, WorkerEvent)>,
    failed: Option<Error>,
}

impl Reports {
    pub(super) fn new(session: SessionId, lane: Arc<Lane>) -> Self {
        let events = Publishers::new(BYTES, Limits::default());
        Self { session, lane, events, published: Mutex::default(), live: Live::new(), files: Arc::default() }
    }

    fn topic(&self) -> Topic<WorkerEvent, u64> {
        SessionsService::events(self.session.clone())
    }

    pub(super) fn open(&self, connection: u64, cx: &Context) -> rrpc::Result<EventFeed<WorkerEvent, u64>> {
        let mut published = self.published.lock();
        if cx.incremental() && connection > published.connection {
            self.lane.observe(|event| {
                // Repeated disconnects without reading must not fill the space left for an exit.
                if let Some((cursor, last)) = &published.observation
                    && *last == event
                    && self.events.replays_tail(self.topic(), cx, *cursor)?
                {
                    return Ok(*cursor);
                }
                let cursor = self.events.publish(self.topic(), event.clone())?;
                self.live.published(&event, cursor.through);
                published.observation = Some((cursor, event));
                Ok(cursor)
            })?;
            published.connection = connection;
        }
        let files = Arc::clone(&self.files);
        Ok(self.events.open(self.topic(), cx)?.on_processed(move |cursor| files.lock().recorded(cursor.through)))
    }

    pub(super) async fn flush(&self) -> rrpc::Result<()> {
        if let Some(error) = self.published.lock().failed {
            return Err(error);
        }
        self.events.flush().await
    }

    /// Returns whether to end the run. A result leaves the lane only once the hub can replay it.
    pub(super) fn publish(&self, mut event: WorkerEvent, mut files: Vec<NewAttachment>, gap: bool) -> bool {
        let mut published = self.published.lock();
        if published.failed.is_some() {
            return true;
        }
        if let WorkerEvent::Said { said, .. } = &mut event {
            said.files = files.iter().map(|file| file.attachment.clone()).collect();
        }
        let mut publish = |event: &WorkerEvent, reserve| {
            self.lane.settle(event, || {
                // The hub can read and acknowledge a file as soon as its event is published.
                let keep = !files.is_empty() && matches!(event, WorkerEvent::Said { .. });
                let held = keep.then(|| self.files.lock());
                let cursor = self.events.publish_reserving(self.topic(), event.clone(), reserve)?;
                if let Some(mut held) = held {
                    held.keep(std::mem::take(&mut files), cursor.through);
                }
                self.live.published(event, cursor.through);
                Ok(cursor)
            })
        };
        let result = if gap {
            compact(event).map_or(Ok(()), |event| publish(&event, 0))
        } else {
            let reserve = if matches!(event, WorkerEvent::Stopped) { 0 } else { RESERVE };
            let mut sent = publish(&event, reserve);
            // The transcript can do without what the agent wrote it as.
            if matches!(sent, Err(Error::Overloaded | Error::TooLarge))
                && let WorkerEvent::Said { said, .. } = &mut event
                && said.raw.take().is_some()
            {
                sent = publish(&event, reserve);
            }
            match sent {
                Ok(()) => return false,
                Err(Error::Overloaded | Error::TooLarge) => publish(&WorkerEvent::OutputLost, 0)
                    .and_then(|()| compact(event).map_or(Ok(()), |event| publish(&event, 0))),
                Err(error) => Err(error),
            }
        };
        if let Err(error) = result {
            let session = &self.session;
            error!(name: "session.unreported", %session, %error, "A session couldn't publish its last events");
            published.failed = Some(error);
            self.lane.takes_only(Takes::Nothing);
        }
        true
    }
}

/// A large turn name, diagnostic or task list must not displace the answer or evidence of exit.
fn compact(mut event: WorkerEvent) -> Option<WorkerEvent> {
    match &mut event {
        WorkerEvent::RunExited { exit, .. } => exit.stderr_tail.clear(),
        WorkerEvent::PromptAccepted { turn, .. } => {
            turn.take_if(|id| id.as_str().len() > 1024);
        }
        WorkerEvent::PromptFailed { failure, .. } => {
            let (PromptFailure::Rejected(cause) | PromptFailure::Launch(cause) | PromptFailure::Unconfirmed(cause)) =
                failure;
            cause.truncate(cause.floor_char_boundary(1024));
        }
        // The hub that asked still has what it asked.
        WorkerEvent::ControlCompleted { control, outcome, .. } => {
            *control = None;
            if let ControlOutcome::Refused(cause) | ControlOutcome::Unconfirmed(cause) = outcome {
                cause.truncate(cause.floor_char_boundary(1024));
            }
        }
        WorkerEvent::ExecutionChanged(now) if now.run.is_none() => {}
        WorkerEvent::EndRunCompleted { outcome: EndRunOutcome::Failed(cause), .. }
        | WorkerEvent::StopFailed { cause } => {
            cause.truncate(cause.floor_char_boundary(1024));
        }
        WorkerEvent::PromptBlocked { .. } | WorkerEvent::Stopped | WorkerEvent::EndRunCompleted { .. } => {}
        WorkerEvent::TurnEnded { .. }
        | WorkerEvent::GoalChanged { .. }
        | WorkerEvent::ConversationOpened { .. }
        | WorkerEvent::ExecutionChanged(_)
        | WorkerEvent::OutputLost
        | WorkerEvent::Said { .. }
        | WorkerEvent::Reported { .. }
        | WorkerEvent::Outstanding { .. } => return None,
    }
    Some(event)
}
