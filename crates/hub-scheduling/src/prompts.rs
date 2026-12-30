use protocol::attachment::Attachment;
use protocol::client::prompts::Timing;
use protocol::model::{AttachmentId, ClientMessageId, DeviceId, QueueOrigin, QueuedCompaction, Seq};
use protocol::prompt::{ModelSelection, Prompt, PromptFrom};
use protocol::worker::executions::{Intent, PromptFailure};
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
    pub device: Option<DeviceId>,
}

impl Submission {
    pub fn new(id: ClientMessageId, prompt: Prompt<AttachmentId>, from: PromptFrom, timing: Timing) -> Self {
        Self { id, prompt, from, timing, compaction: None, device: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptRecord {
    pub id: ClientMessageId,
    pub revision: u64,
    /// Always with its selection.
    pub prompt: Prompt<Attachment>,
    /// Who last wrote it.
    pub from: PromptFrom,
    /// The authenticated device that wrote the text, when known.
    pub device: Option<DeviceId>,
    /// Who first sent it, and so whose files it carries. An edit leaves it.
    pub origin: QueueOrigin,
    pub compaction: Option<QueuedCompaction>,
    pub intent: Intent,
    pub disposition: Disposition,
    /// Its `UserPrompt` in the chat's log. `None` while it can still be edited.
    pub logged: Option<Seq>,
}

/// The dispatcher needs the whole prompt. A reader can explain the same decision from its scheduling fields.
pub trait Scheduled {
    fn plan(&self) -> PromptPlan<'_>;
}

pub struct PromptPlan<'a> {
    pub id: &'a ClientMessageId,
    pub disposition: &'a Disposition,
    pub intent: Intent,
    pub selection: Option<&'a ModelSelection>,
    pub has_files: bool,
    pub compaction: bool,
}

impl Scheduled for PromptRecord {
    fn plan(&self) -> PromptPlan<'_> {
        PromptPlan {
            id: &self.id,
            disposition: &self.disposition,
            intent: self.intent,
            selection: self.prompt.selection.as_deref(),
            has_files: !self.prompt.files.is_empty(),
            compaction: self.compaction.is_some(),
        }
    }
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
        PromptFrom::Chat { .. } => QueueOrigin::Chat,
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
