use super::ChatView;
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{AttachmentId, ClientMessageId, Seq, SessionId};
use crate::prompt::Prompt;

/// Every reply means only that the hub has saved the request. The view and the transcript say what comes of it.
#[rrpc::service]
pub trait ChatViews {
    /// Each delivery is the whole view.
    #[subscription]
    fn view(session: SessionId) -> State<ChatView, ChatView>;

    /// Its files have to be in the chat first. Asking again with the same ID changes nothing and gets where the prompt
    /// is now.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn submit(
        session: SessionId,
        id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
        timing: Timing,
    ) -> Command<Result<Saved, PromptRefusal>>;

    /// Sends a queued prompt as a fresh one would go. One that has gone out already stays as it is.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn send_now(session: SessionId, id: ClientMessageId) -> Command<Result<(), PromptRefusal>>;

    /// Only while it's queued. It keeps its place and its files.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn edit(session: SessionId, id: ClientMessageId, text: String) -> Command<Result<(), PromptRefusal>>;

    /// Takes a prompt out of the queue. Taking out one that's gone already changes nothing.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn withdraw(session: SessionId, id: ClientMessageId) -> Command<Result<(), PromptRefusal>>;

    /// Ends the chat's work and withdraws the prompts on their way. Those queued stay.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn stop(session: SessionId) -> Command<Result<(), PromptRefusal>>;
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timing {
    /// Steers the active turn if it can. Resumes a chat that failed or was stopped.
    #[n(1)]
    Now,
    /// Reserves a later turn. The person can edit it until the hub promotes it.
    #[n(2)]
    Later,
}

#[must_use]
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    /// In the transcript, at `logged`.
    #[n(1)]
    Sent {
        #[n(1)]
        logged: Seq,
    },
    /// As a typed `/compact` also can be when it was to go now.
    #[n(2)]
    Queued,
}

#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PromptRefusal {
    #[n(1)]
    #[error("This chat is stopping. Try again once it stops.")]
    Stopping,
    #[n(2)]
    #[error("This chat’s goal isn’t finished. Finish or clear it before switching agents.")]
    UnfinishedGoal,
    #[n(3)]
    #[error("Queue the prompt for later or wait until the chat is idle to switch agents.")]
    AgentBusy,
    #[n(4)]
    #[error("This prompt has already been sent.")]
    AlreadySent,
    /// The chat or the prompt.
    #[n(5)]
    #[error("This is no longer here.")]
    Missing,
    #[n(6)]
    #[error("A file with this prompt is no longer here. Add it again.")]
    MissingFile,
    #[n(7)]
    #[error("{0}")]
    Other(#[n(1)] String),
    #[n(8)]
    #[error("The hub couldn’t accept this.")]
    Unknown,
}
