use protocol::client::reader::{Body, Item, ItemId};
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

#[cfg(test)]
mod tests {
    use protocol::event::ContentBlock;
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
