//! GPUI keeps an element's state under the element's ID, so an item keeps one key from pending to recorded, and every
//! element ID for an item comes from its key here. A button belongs to one event and never changes state, so it's keyed
//! by that event's `seq`.

use gpui_kit::ElementId;
use protocol::client::window::CallGroup;
use protocol::model::{AttachmentId, ClientMessageId, MessageId, Seq, ToolUseId};

use crate::task_lines::Group;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ItemKey {
    /// By the ID the client that sent it chose, pending or recorded.
    Prompt(ClientMessageId),
    /// By its message and its place in that message.
    Block(MessageId, u32),
    /// Anything else, by its event and its place in that event.
    Event(Seq, usize),
    /// A diagnostic and the message it explains can share a sequence.
    Diagnostic(Seq),
    /// By the ID its client chose.
    Attachment(AttachmentId),
    /// A call drawn from a record rather than an event, such as a subagent's newest.
    Call(ToolUseId),
    /// What a subagent wrote just before a call, from its record.
    Before(ToolUseId),
    /// What a subagent has written since its newest call, from its record.
    After(ToolUseId),
    /// What a subagent that's made no call has written since it started, by the ID of the call that started it. That
    /// call can be another subagent's newest, whose own words since it are [`ItemKey::After`] it, and both are drawn in
    /// one row.
    Since(ToolUseId),
    Tasks(Group),
}

impl ItemKey {
    /// By its first call, which might not be loaded.
    pub(crate) fn of_group(group: &CallGroup) -> Self {
        ItemKey::Event(group.first.seq, usize::try_from(group.first.member).unwrap_or(usize::MAX))
    }

    /// One sent without an ID is its event.
    pub(crate) fn prompt(seq: Seq, client_msg_id: Option<&ClientMessageId>) -> Self {
        client_msg_id.map_or(ItemKey::Event(seq, 0), |id| ItemKey::Prompt(id.clone()))
    }

    /// Keeps the key it had while it streamed, when its event says where it sits in its message. Otherwise it's known
    /// by its place in its event.
    pub(crate) fn recorded_block(
        seq: Seq,
        position: usize,
        message: Option<&MessageId>,
        first_index: Option<u32>,
    ) -> Self {
        let index = first_index.and_then(|_| in_message(position, first_index));
        match (message, index) {
            (Some(message), Some(index)) => ItemKey::Block(message.clone(), index),
            _ => ItemKey::Event(seq, position),
        }
    }

    /// Spelled out in full, so no two items or parts can share one.
    pub(crate) fn element(&self, part: &str) -> ElementId {
        let name = match self {
            ItemKey::Prompt(id) => format!("{part}/prompt/{id}"),
            ItemKey::Block(message, index) => format!("{part}/block/{message}/{index}"),
            ItemKey::Event(seq, position) => format!("{part}/event/{seq}/{position}"),
            ItemKey::Diagnostic(seq) => format!("{part}/diagnostic/{seq}"),
            ItemKey::Attachment(id) => format!("{part}/attachment/{id}"),
            ItemKey::Call(id) => format!("{part}/call/{id}"),
            ItemKey::Before(id) => format!("{part}/before/{id}"),
            ItemKey::After(id) => format!("{part}/after/{id}"),
            ItemKey::Since(id) => format!("{part}/since/{id}"),
            ItemKey::Tasks(group) => format!("{part}/tasks/{}", group.name()),
        };
        ElementId::Name(name.into())
    }
}

/// Counted on from `first_index`, where the deltas that streamed it numbered the event's first block, or from the
/// event's first block when nothing streamed. `None` past what a `u32` holds.
pub(crate) fn in_message(position: usize, first_index: Option<u32>) -> Option<u32> {
    u32::try_from(position).ok()?.checked_add(first_index.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_keeps_its_id_from_pending_to_recorded() {
        let id = ClientMessageId::from("p1");

        let pending = ItemKey::Prompt(id.clone()).element("prompt");
        let recorded = ItemKey::prompt(Seq::new(7), Some(&id)).element("prompt");

        assert_eq!(pending, recorded);
    }

    #[test]
    fn a_block_keeps_its_id_from_streaming_to_recorded() {
        let message = MessageId::from("msg_1");

        let streaming = ItemKey::Block(message.clone(), 2).element("text");
        let recorded = ItemKey::recorded_block(Seq::new(9), 0, Some(&message), Some(2)).element("text");

        assert_eq!(streaming, recorded);
        assert_eq!(
            ItemKey::recorded_block(Seq::new(9), 1, None, Some(2)),
            ItemKey::Event(Seq::new(9), 1),
            "nothing streamed"
        );
    }

    #[test]
    fn no_two_items_or_parts_share_an_id() {
        let ids = [
            ItemKey::Diagnostic(Seq::new(1)).element("text"),
            ItemKey::Event(Seq::new(1), 256).element("text"),
            ItemKey::Event(Seq::new(2), 0).element("text"),
            ItemKey::Event(Seq::new(1), 0).element("text"),
            ItemKey::Event(Seq::new(1), 0).element("output"),
            ItemKey::Block("a".into(), 0).element("text"),
            ItemKey::Block("b".into(), 0).element("text"),
            ItemKey::Block("a".into(), 1).element("text"),
            ItemKey::Block("1".into(), 0).element("text"),
            ItemKey::prompt(Seq::new(3), None).element("text"),
            ItemKey::Prompt("1".into()).element("text"),
            ItemKey::Attachment("1".into()).element("text"),
            ItemKey::Call("1".into()).element("text"),
            ItemKey::Before("1".into()).element("text"),
            ItemKey::After("1".into()).element("text"),
            ItemKey::Since("1".into()).element("text"),
            ItemKey::Tasks(Group::Tasks(crate::task_lines::TaskGroup::Subagents)).element("text"),
            ItemKey::Tasks(Group::Tasks(crate::task_lines::TaskGroup::Commands)).element("text"),
            ItemKey::Tasks(Group::Follows).element("text"),
        ];

        for (i, id) in ids.iter().enumerate() {
            assert!(!ids[i + 1..].contains(id), "{id:?} is shared");
        }
    }
}
