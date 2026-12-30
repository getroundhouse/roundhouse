use crate::client::chats::ChatRefusal;
use crate::client::queue::{Queue, QueueCursor};
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{AttachmentId, ChatId, ClientMessageId, QueuedPrompt, Seq};
use crate::prompt::Prompt;

/// A successful command means the hub saved the request. The queue and the transcript say what comes of it.
#[rrpc::service]
pub trait Prompts {
    /// Start with `None`. Keep each following page only while the preceding page still names its cursor.
    /// A missing or deleted chat ends the subscription with Expired.
    #[subscription]
    fn queue(chat: ChatId, after: Option<QueueCursor>) -> State<Queue, Queue>;

    /// The complete prompt for editing. Returns Expired if it changed or left the queue.
    #[subscription]
    fn read_queued(chat: ChatId, id: ClientMessageId, revision: u64) -> Snapshot<QueuedPrompt>;

    /// Its files have to be in the chat first. Asking again with the same ID never sends it twice.
    /// The receipt says whether it entered the log. The queue shows whether it still waits.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn submit(
        chat: ChatId,
        id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
        timing: Timing,
    ) -> Command<Result<Saved, PromptRefusal>>;

    /// Sends a queued prompt as a fresh one would go. One that has gone out already stays as it is.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn send_now(chat: ChatId, id: ClientMessageId) -> Command<Result<(), PromptRefusal>>;

    /// Only while queued, against the revision the editor opened. Returns the saved revision for continued typing.
    /// Identical text succeeds without changing the writer or revision.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn edit_queued(
        chat: ChatId,
        id: ClientMessageId,
        revision: u64,
        text: String,
    ) -> Command<Result<u64, PromptRefusal>>;

    /// Takes a prompt out of the queue. Taking out one that's gone already changes nothing.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn withdraw(chat: ChatId, id: ClientMessageId) -> Command<Result<(), PromptRefusal>>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn compact(id: ChatId, client_msg_id: ClientMessageId, keeping: Option<String>)
    -> Command<Result<(), ChatRefusal>>;

    /// Continue in a new conversation only if the failed reply is still the latest.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn retry_fresh(id: ChatId, reply: Seq) -> Command<Result<(), ChatRefusal>>;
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
    /// Accepted without entering the log. A retry after removal returns this same receipt.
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
    #[n(9)]
    #[error("This queued prompt changed. Copy your edits, then cancel and reopen it to see the latest text.")]
    EditConflict,
    #[n(8)]
    #[error("The hub couldn’t accept this.")]
    Unknown,
}
