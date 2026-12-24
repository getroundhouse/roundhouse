use serde::{Deserialize, Serialize};

use super::ClientMessageId;
use crate::attachment::Attachment;
use crate::prompt::{Prompt, PromptFrom};

/// The hub sends the first in a session's queue as a new turn once the agent has nothing left to do, unless the
/// queue is held. It's held once the person stops the agent, the agent goes away mid-turn or fails, or the hub can't
/// give it the prompt, until the turn of a prompt the person sends ends. It's recorded under the same `client_msg_id`,
/// as a `CompactionAsked` when `compaction` is set.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct QueuedPrompt {
    #[n(1)]
    pub client_msg_id: ClientMessageId,
    /// An edit keeps the files and the prompt's place in the queue.
    #[serde(flatten)]
    #[n(2)]
    pub prompt: Prompt<Attachment>,
    /// Who last changed the text. Sending it unchanged preserves the writer.
    #[serde(default, skip_serializing_if = "PromptFrom::is_person")]
    #[n(3)]
    pub from: PromptFrom,
    /// Where the prompt came from and when to deliver it, both fixed when queued. Absent on older queues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub intent: Option<QueueIntent>,
    /// Set by the hub when it reads the text as a `/compact`, and read again whenever the text changes. An older
    /// client shows the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub compaction: Option<QueuedCompaction>,
}

impl QueuedPrompt {
    /// Before edits could change the writer, the writer also told us how a prompt was queued.
    pub fn intent(&self) -> QueueIntent {
        self.intent.unwrap_or(match self.from {
            PromptFrom::Person | PromptFrom::FreshContext => QueueIntent::PERSON,
            PromptFrom::Session { .. } if self.prompt.separate_turn => QueueIntent::chat(QueueDelivery::Queue),
            PromptFrom::Session { .. } => QueueIntent::chat(QueueDelivery::Steer),
            PromptFrom::QuestionReply { .. } | PromptFrom::ProposalResponse { .. } | PromptFrom::Follow { .. } => {
                QueueIntent::HUB
            }
            PromptFrom::Unknown => QueueIntent { origin: QueueOrigin::Unknown, delivery: QueueDelivery::Unknown },
        })
    }

    pub fn steers(&self) -> bool {
        self.compaction.is_none() && self.intent().delivery == QueueDelivery::Steer
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueIntent {
    #[n(1)]
    pub origin: QueueOrigin,
    #[n(2)]
    pub delivery: QueueDelivery,
}

impl QueueIntent {
    pub const HUB: Self = Self { origin: QueueOrigin::Hub, delivery: QueueDelivery::Steer };
    pub const PERSON: Self = Self { origin: QueueOrigin::Person, delivery: QueueDelivery::Queue };

    pub fn chat(delivery: QueueDelivery) -> Self {
        Self { origin: QueueOrigin::Chat, delivery }
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QueueOrigin {
    #[n(1)]
    Person,
    /// A start or message from another chat carries its own copies of any files.
    #[n(2)]
    Chat,
    #[n(3)]
    Hub,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QueueDelivery {
    #[n(1)]
    Steer,
    #[n(2)]
    Queue,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct QueuedCompaction {
    /// `None` for an agent that doesn't read what to keep.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub keeping: Option<String>,
}
