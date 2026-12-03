use serde::{Deserialize, Serialize};

use super::ClientMessageId;
use crate::attachment::Attachment;
use crate::prompt::{Prompt, PromptFrom};

/// The hub sends the first in a session's queue as a turn of its own once the agent has nothing left to do, unless the
/// queue is held. It's held once the person stops the agent, the agent goes away mid-turn or fails, or the hub can't
/// give it the prompt, until the turn of a prompt the person sends ends. It's recorded under the same `client_msg_id`,
/// as a `CompactionAsked` when `compaction` is set.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct QueuedPrompt {
    pub client_msg_id: ClientMessageId,
    /// Changing a queued prompt changes only its text.
    #[serde(flatten)]
    pub prompt: Prompt<Attachment>,
    #[serde(default, skip_serializing_if = "PromptFrom::is_person")]
    pub from: PromptFrom,
    /// Set by the hub when it reads the text as a `/compact`, and read again whenever the text changes. An older client
    /// shows the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compaction: Option<QueuedCompaction>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct QueuedCompaction {
    /// `None` for an agent that doesn't read what to keep.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keeping: Option<String>,
}
