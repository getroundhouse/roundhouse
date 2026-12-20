use protocol::attachment::NewAttachment;
use protocol::capability::Report;
use protocol::event::{EventBody, ExitReason};
use protocol::tail::{Retrying, StreamDelta};

#[derive(Debug)]
pub enum AgentOutput {
    Event {
        body: EventBody,
        raw: Option<String>,
        /// For the hub to keep. `raw` is without their bytes.
        attachments: Vec<NewAttachment>,
    },
    Delta(StreamDelta),
    /// Only the newest matters, and only until the agent writes again, so it's live, as a delta is.
    Retrying(Retrying),
    Report(Report),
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
        AgentOutput::Event { body, raw, attachments: Vec::new() }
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
            AgentOutput::Delta(_) | AgentOutput::Retrying(_) | AgentOutput::Report(_) => None,
        }
    }
}
