//! A row can hold several prompts and part of a message. Members of one message share a text cache entry.

use std::sync::Arc;

use client_core::session_log::SessionLog;
use protocol::client::reader::{Body, Item, ItemId};
use protocol::event::ContentBlock;
use protocol::prompt::PromptFrom;

use crate::item_key::ItemKey;

pub(crate) fn key_of(item: &Item) -> ItemKey {
    let ItemId { seq, member } = item.order.id;
    let position = usize::try_from(member).unwrap_or(usize::MAX);
    if let Body::Assistant { message_id, first_index, .. } = &item.body {
        return ItemKey::recorded_block(seq, position, message_id.as_ref(), *first_index);
    }
    if let Body::UserPrompt { client_msg_id, from, .. } = &item.body
        && !matches!(from, PromptFrom::ProposalResponse { .. })
    {
        return ItemKey::prompt(seq, client_msg_id.as_ref());
    }
    ItemKey::Event(seq, position)
}

#[derive(Clone, Copy)]
pub(super) struct Recorded<'a> {
    pub(super) first: &'a Item,
    rest: &'a [Arc<Item>],
}

impl<'a> Recorded<'a> {
    pub(super) fn in_row(log: &'a SessionLog, row: usize) -> impl Iterator<Item = Self> {
        log.items_at(row).chunk_by(|a, b| a.order.id.seq == b.order.id.seq).filter_map(|group| {
            let (first, rest) = group.split_first()?;
            // A prompt moved here already owns the settlement's text position.
            (!matches!(first.body, Body::PromptTaken { .. } | Body::PromptDropped { .. }))
                .then_some(Self { first, rest })
        })
    }

    pub(super) fn prompt(first: &'a Item) -> Self {
        Self { first, rest: &[] }
    }

    pub(super) fn blocks(self) -> impl Iterator<Item = (&'a Item, &'a ContentBlock)> {
        std::iter::once(self.first)
            .chain(self.rest.iter().map(Arc::as_ref))
            .filter_map(|item| Some((item, item.block()?)))
    }
}

#[cfg(test)]
mod tests {
    use protocol::model::Seq;

    use super::*;
    #[test]
    fn a_recorded_block_is_known_by_its_place_in_its_message() {
        let key = |first_index| {
            let body = Body::Assistant {
                message_id: Some("m".into()),
                model: None,
                block: Some(ContentBlock::text("a")),
                first_index,
            };
            key_of(&protocol::fixtures::item(Seq::new(7), body))
        };

        assert_eq!(key(Some(2)), ItemKey::Block("m".into(), 2));
        assert_eq!(key(None), ItemKey::Event(Seq::new(7), 0), "nothing streamed");
    }
}
