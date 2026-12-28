use protocol::attachment::Attachment;
use protocol::client::chat_view::Timing;
use protocol::model::{AttachmentId, ClientDevice, ClientMessageId, QueueOrigin, QueuedCompaction, Seq};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::sessions::{Intent, PromptFailure};
use serde::{Deserialize, Serialize};

/// What someone asks the hub to deliver. Asking again with the same ID changes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Submission {
    pub id: ClientMessageId,
    /// The chat has these files already.
    pub prompt: Prompt<AttachmentId>,
    pub from: PromptFrom,
    pub timing: Timing,
    /// For a prompt that asks the agent to compact its conversation. It takes a separate turn.
    pub compaction: Option<QueuedCompaction>,
    /// The client it came from, which has to have the conversation for one said out loud.
    pub device: Option<ClientDevice>,
}

impl Submission {
    pub fn new(id: ClientMessageId, prompt: Prompt<AttachmentId>, from: PromptFrom, timing: Timing) -> Self {
        Self { id, prompt, from, timing, compaction: None, device: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptRecord {
    pub id: ClientMessageId,
    /// Always with its selection.
    pub prompt: Prompt<Attachment>,
    /// Who last wrote it.
    pub from: PromptFrom,
    /// Who first sent it, and so whose files it carries. An edit leaves it.
    pub origin: QueueOrigin,
    pub compaction: Option<QueuedCompaction>,
    pub intent: Intent,
    pub disposition: Disposition,
    /// Its `UserPrompt` in the chat's log. `None` while it can still be edited.
    pub logged: Option<Seq>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Disposition {
    Queued,
    /// The hub owes delivery, whether or not an attempt is under way.
    Pending,
    Delivered,
    Ended {
        how: Ending,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    Failed(PromptFailure),
    Withdrawn(Attempt),
    /// Taken out of the queue. Only its ID stays, so a late retry can't bring it back.
    Removed,
}

pub fn origin_of(from: &PromptFrom) -> QueueOrigin {
    match from {
        PromptFrom::Person | PromptFrom::FreshContext => QueueOrigin::Person,
        PromptFrom::Session { .. } => QueueOrigin::Chat,
        PromptFrom::ProposalResponse { .. } | PromptFrom::QuestionReply { .. } | PromptFrom::Follow { .. } => {
            QueueOrigin::Hub
        }
        PromptFrom::Unknown => QueueOrigin::Unknown,
    }
}

/// What's known of the last attempt to deliver a prompt that Stop withdrew.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Attempt {
    NotDelivered,
    /// It can still succeed.
    Unknown,
    Accepted,
    Failed(PromptFailure),
}
