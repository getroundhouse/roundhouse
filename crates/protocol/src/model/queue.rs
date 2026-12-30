use serde::{Deserialize, Serialize};

use super::ClientMessageId;
use crate::attachment::Attachment;
use crate::prompt::{Prompt, PromptFrom};

/// The hub sends the first in a chat's queue as a new turn once the agent has nothing left to do, unless the
/// queue is held. It's held once the person stops the agent, the agent goes away mid-turn or fails, or the hub can't
/// give it the prompt, until the turn of a prompt the person sends ends. It's recorded under the same `client_msg_id`,
/// as a `CompactionAsked` when `compaction` is set.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedPrompt {
    #[n(1)]
    pub client_msg_id: ClientMessageId,
    /// Starts at zero and advances only when the text changes.
    #[n(6)]
    pub revision: u64,
    /// An edit keeps the files and the prompt's place in the queue.
    #[n(2)]
    pub prompt: Prompt<Attachment>,
    /// Who last changed the text. Sending it unchanged preserves the writer.
    #[n(3)]
    pub from: PromptFrom,
    /// Set by the hub when it reads the text as a `/compact`, and read again whenever the text changes.
    #[n(5)]
    pub compaction: Option<QueuedCompaction>,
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

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct QueuedCompaction {
    /// `None` for an agent that doesn't read what to keep.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub keeping: Option<String>,
}
