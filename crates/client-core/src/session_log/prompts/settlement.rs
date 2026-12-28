use std::sync::Arc;

use protocol::client::reader::{Body, Delivery, Item};
use protocol::model::{PromptFrom, Seq, Settlement};

use super::super::SessionLog;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptState {
    Waiting,
    Taken,
    Dropped,
}

impl SessionLog {
    /// The visible item includes the latest delivery, even when its decision is outside the window.
    pub fn prompt_state(&self, seq: Seq) -> PromptState {
        let held = self.item_of(seq);
        match held.map(|item| item.delivery) {
            Some(Delivery::Waiting) => return PromptState::Waiting,
            Some(Delivery::Taken(_)) => return PromptState::Taken,
            Some(Delivery::Dropped(_)) => return PromptState::Dropped,
            Some(Delivery::Unreported) | None => {}
        }
        match self.outline.settled(seq).and_then(|at| at.how) {
            Some(Settlement::Taken) => PromptState::Taken,
            Some(Settlement::Dropped) => PromptState::Dropped,
            // In older histories the agent didn't report delivery. A prompt left behind on an older page
            // no longer waits, even if we don't hold the rest of that turn.
            Some(Settlement::Unknown) | None => {
                if held.is_some_and(|item| !self.holds(Self::row_at(item.order.position) + 1..self.row_count())) {
                    PromptState::Taken
                } else {
                    PromptState::Waiting
                }
            }
        }
    }

    /// When a prompt isn't held, the outline can still locate its delivery or the question it answered.
    pub fn row_drawing(&self, seq: Seq) -> Option<usize> {
        if let Some(item) = self.item_of(seq) {
            if let Body::UserPrompt { from: PromptFrom::QuestionReply { asked_at, .. }, .. } = &item.body {
                return Some(Self::row_at(*asked_at));
            }
            if item.delivery == Delivery::Waiting && matches!(item.body, Body::UserPrompt { .. }) {
                return Some(self.row_count());
            }
            if item.delivery != Delivery::Unreported {
                return Some(Self::row_at(item.order.position));
            }
        }
        self.outline
            .question_place(seq)
            .map(Self::row_at)
            .or_else(|| self.outline.delivery_row(seq, self.row_count()))
            .or_else(|| self.row_of(seq))
    }

    /// Recorded prompts at the tail, oldest first. An answer stays on its question.
    pub fn waiting_prompts(&self) -> Vec<&Item> {
        self.items().iter().map(Arc::as_ref).filter(|item| {
            item.delivery == Delivery::Waiting
                && matches!(&item.body, Body::UserPrompt { from, .. } if !matches!(from, PromptFrom::QuestionReply { .. }))
        }).collect()
    }

    /// Across the whole chat, not only what's loaded.
    pub fn prompted_after(&self, seq: Seq) -> bool {
        self.outline.newest_prompt().is_some_and(|newest| newest > seq)
    }

    pub fn has_prompts_waiting(&self) -> bool {
        !self.pending.is_empty()
            || self
                .items()
                .iter()
                .any(|item| matches!(item.body, Body::UserPrompt { .. }) && item.delivery == Delivery::Waiting)
            || self.outline.newest_prompt().is_some_and(|seq| self.row_drawing(seq) == Some(self.row_count()))
    }
}
