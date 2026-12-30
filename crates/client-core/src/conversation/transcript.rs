use std::sync::Arc;

use protocol::client::reader::{Body, Delivery, Item};
use protocol::model::Seq;

use super::{Do, Reading};
use crate::transcript_log::TranscriptLog;

impl Reading {
    pub(super) fn opened(log: &TranscriptLog) -> Self {
        let mut reading = Self::from(log.tail());
        reading.through = log.through();
        reading
    }

    pub(super) fn through(&self) -> Seq {
        self.through
    }

    pub(super) fn changed(&mut self, log: &TranscriptLog, earlier: &[Arc<Item>]) -> Vec<Do> {
        // On reconnect the tail can arrive before the saved replies it follows.
        if !log.complete() || log.through() < self.through {
            return Vec::new();
        }
        if self.caught_up && log.through() == self.through {
            return self.streaming(log.tail());
        }
        let mut said = self.saved(log, earlier);
        self.caught_up = true;
        said.extend(self.streaming(log.tail()));
        said
    }

    pub(super) fn saved(&mut self, log: &TranscriptLog, earlier: &[Arc<Item>]) -> Vec<Do> {
        let mut said = Vec::new();
        // A moved prompt reports its acceptance on the original item. Apply it at the acceptance sequence.
        let mut items: Vec<_> = earlier.iter().chain(log.items()).collect();
        let at = |item: &Item| match item.delivery {
            Delivery::Taken(seq) => seq,
            Delivery::Dropped(_) | Delivery::Waiting | Delivery::Unreported => item.order.id.seq,
        };
        items.sort_by_key(|item| (at(item), item.order.id));
        for group in items.chunk_by(|a, b| a.order.id.seq == b.order.id.seq) {
            let item = &group[0];
            // A recovery page may already reflect a later prompt acceptance.
            if at(item) > log.through() {
                continue;
            }
            let body = &item.body;
            if at(item) <= self.through {
                if !self.caught_up
                    && let Body::Assistant { message_id: Some(message), .. } = body
                {
                    self.before(message);
                }
            } else if let Body::Assistant { message_id: Some(message), first_index, .. } = body {
                let blocks = group.iter().filter_map(|item| {
                    Some((first_index.unwrap_or(0).checked_add(item.order.id.member)?, item.block()?))
                });
                self.assistant(message, item.interaction, blocks, &mut said);
            } else if matches!(body, Body::AgentUser { .. } | Body::TurnEnded { .. } | Body::AgentExited { .. }) {
                self.finish_others(None, &mut said);
            } else if matches!(body, Body::OwnTurn(_) | Body::PromptTaken { .. })
                || matches!(item.delivery, Delivery::Taken(_))
            {
                self.resumed();
            }
        }
        self.through = log.through();
        said
    }
}
