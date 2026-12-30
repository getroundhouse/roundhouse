use protocol::client::reader::{Body, Delivery, Item};
use protocol::model::PromptFrom;

use super::super::TranscriptLog;
use super::super::row::{Recorded, events};

impl TranscriptLog {
    /// Recorded prompts at the tail, oldest first.
    pub(in super::super) fn waiting_prompts(&self) -> Vec<Recorded<'_>> {
        events(self.items()).filter(|event| waits(event.first())).collect()
    }
}

/// At the tail. An answer stays on its question even while it waits.
fn waits(item: &Item) -> bool {
    item.delivery == Delivery::Waiting
        && matches!(&item.body, Body::UserPrompt { from, .. } if !matches!(from, PromptFrom::QuestionReply { .. }))
}
