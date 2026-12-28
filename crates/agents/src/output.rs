use std::time::{SystemTime, UNIX_EPOCH};

use protocol::attachment::NewAttachment;
use protocol::capability::Report;
use protocol::event::{EventBody, EventClock, EventTiming, ExitReason};
use protocol::tail::{Retrying, StreamDelta};

#[derive(Debug)]
pub enum AgentOutput {
    Event {
        body: EventBody,
        timing: Option<EventTiming>,
        raw: Option<String>,
        /// For the hub to keep. `raw` is without their bytes.
        attachments: Vec<NewAttachment>,
    },
    Delta(StreamDelta),
    /// Only the newest matters, and only until the agent writes again, so it's live, as a delta is.
    Retrying(Retrying),
    Report(Report),
    /// Only from a run asked to report it.
    Execution(crate::ExecutionReport),
    /// Always the last thing sent.
    Exited {
        code: Option<i32>,
        signal: Option<i32>,
        stderr_tail: Vec<String>,
        requested: bool,
    },
}

impl AgentOutput {
    pub fn event(body: EventBody, raw: Option<String>) -> Self {
        Self::event_with_attachments(body, raw, Vec::new())
    }

    pub(crate) fn event_with_attachments(
        body: EventBody,
        raw: Option<String>,
        attachments: Vec<NewAttachment>,
    ) -> Self {
        Self::Event { body, raw, attachments, timing: Self::worker_time() }
    }

    pub fn worker_time() -> Option<EventTiming> {
        let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        let occurred_at_ms = i64::try_from(elapsed.as_millis()).ok()?;
        Some(EventTiming { occurred_at_ms, clock: EventClock::Worker, replayed: false })
    }

    pub fn exit_event(code: Option<i32>, signal: Option<i32>, stderr_tail: Vec<String>, requested: bool) -> EventBody {
        let reason = if requested { ExitReason::Requested } else { ExitReason::Unexpected };
        EventBody::AgentExited { reason, code, signal, stderr_tail }
    }

    pub fn recorded(&self) -> Option<EventBody> {
        match self {
            AgentOutput::Event { body, .. } => Some(body.clone()),
            AgentOutput::Exited { code, signal, stderr_tail, requested } => {
                Some(Self::exit_event(*code, *signal, stderr_tail.clone(), *requested))
            }
            AgentOutput::Delta(_) | AgentOutput::Retrying(_) | AgentOutput::Report(_) | AgentOutput::Execution(_) => {
                None
            }
        }
    }
}
