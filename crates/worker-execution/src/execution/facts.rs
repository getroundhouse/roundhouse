use agent_interface::AgentOutput;
use protocol::model::{ClientMessageId, RunId};
use protocol::worker::executions::{LiveChange, WorkerEvent};

/// In the order the chat observed them. Only the reporter can say which have reached the stream.
#[derive(Debug)]
pub(super) enum Fact {
    Event(WorkerEvent),
    /// A late acceptance can still settle this prompt. Only the worker logs the cause.
    PromptUnsettled {
        prompt: ClientMessageId,
        run: RunId,
        cause: String,
    },
    /// Only for whoever is watching the agent write.
    Live {
        run: RunId,
        change: LiveChange,
    },
    /// Agent output for history. The chat publishes the end of a turn as an event instead.
    Said {
        run: RunId,
        output: Box<AgentOutput>,
    },
}
