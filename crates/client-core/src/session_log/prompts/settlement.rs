use std::sync::Arc;

use protocol::client::reader::{Body, Delivery, Item};
use protocol::model::{PromptFrom, Seq};

use super::super::SessionLog;

impl SessionLog {
    /// Where the prompt is loaded, or where the outline says it's drawn.
    pub fn row_drawing(&self, seq: Seq) -> Option<usize> {
        self.row_of(seq).or_else(|| self.outline.row(seq, self.row_count()))
    }

    /// Recorded prompts at the tail, oldest first.
    pub fn waiting_prompts(&self) -> Vec<&Item> {
        self.items().iter().map(Arc::as_ref).filter(|item| waits(item)).collect()
    }
}

/// At the tail. An answer stays on its question even while it waits.
fn waits(item: &Item) -> bool {
    item.delivery == Delivery::Waiting
        && matches!(&item.body, Body::UserPrompt { from, .. } if !matches!(from, PromptFrom::QuestionReply { .. }))
}
