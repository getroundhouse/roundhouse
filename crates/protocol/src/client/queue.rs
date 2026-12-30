use crate::model::{ChatId, ClientMessageId, PromptLine, QueuedCompaction, QueuedPrompt};
use crate::prompt::{ModelSelection, PromptFrom};
use crate::short_text::one_line;

/// One page of prompts in the order the hub will send them.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queue {
    #[n(1)]
    pub chat: ChatId,
    #[n(2)]
    pub rows: Vec<QueueRow>,
    #[n(3)]
    pub next: Option<QueueCursor>,
}

impl Queue {
    /// Enough to fill the queue card even on a tall display.
    pub const PAGE_SIZE: usize = 64;
}

/// An exclusive boundary. Removing or editing a prompt leaves every other position intact.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QueueCursor {
    #[n(1)]
    pub position: i64,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueRow {
    #[n(1)]
    pub client_msg_id: ClientMessageId,
    #[n(2)]
    pub revision: u64,
    #[n(3)]
    pub preview: String,
    #[n(4)]
    pub selection: Option<Box<ModelSelection>>,
    #[n(5)]
    pub from: PromptFrom,
    #[n(6)]
    pub file_count: u32,
    /// Only for a single file.
    #[n(7)]
    pub file_name: Option<String>,
    /// The instruction about what to keep is also a preview.
    #[n(8)]
    pub compaction: Option<QueuedCompaction>,
}

impl From<&QueuedPrompt> for QueueRow {
    fn from(queued: &QueuedPrompt) -> Self {
        let prompt = &queued.prompt;
        let preview = |text: &str| one_line(text, PromptLine::MOST_CHARS);
        Self {
            client_msg_id: queued.client_msg_id.clone(),
            revision: queued.revision,
            preview: preview(&prompt.text),
            selection: prompt.selection.clone(),
            from: queued.from.clone(),
            file_count: u32::try_from(prompt.files.len()).unwrap_or(u32::MAX),
            file_name: match prompt.files.as_slice() {
                [only] => Some(preview(&only.name)),
                _ => None,
            },
            compaction: queued
                .compaction
                .as_ref()
                .map(|compact| QueuedCompaction { keeping: compact.keeping.as_deref().map(preview) }),
        }
    }
}

impl rrpc::Apply<Self> for Queue {
    fn apply(&mut self, next: Self, _: u64) -> rrpc::Result<()> {
        if next.chat != self.chat {
            return Err(rrpc::Error::Malformed);
        }
        *self = next;
        Ok(())
    }
}
