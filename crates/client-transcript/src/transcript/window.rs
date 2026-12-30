use std::ops::Range;

use client_core::transcript_log::{Position, Row, TranscriptLog};
use protocol::client::reader::ItemId;
use protocol::client::window::{Filter, INITIAL_ITEMS, MAX_ITEMS, MAX_SIDE, Window};

use super::Transcript;

impl Transcript {
    /// An explicit jump supersedes a move that's still loading. An outline entry
    /// can be drawn by another item, such as a question that shows its answer.
    pub(super) fn request_line(&self, row: usize) {
        let filter = self.window_filter();
        if row >= self.log.row_count() {
            self.reader.move_window(latest(filter));
        } else if !self.log.covers(row) || self.log.window() != Some(self.reader.requested()) {
            self.reader.move_window(around(
                row,
                self.log.row(row).and_then(Row::first).map(|item| item.order.id),
                filter,
            ));
        }
    }

    pub(super) fn window_request(&self) -> impl Fn(Range<usize>, Option<usize>) + use<> {
        let chat = self.reader.active().map(std::rc::Rc::downgrade);
        let log = self.log.clone();
        let filter = self.window_filter();
        let selected = self.selected_item();
        move |rows, focus| {
            if let Some(chat) = chat.as_ref().and_then(std::rc::Weak::upgrade)
                && let Some(window) = wanted(&log, rows, focus, selected, chat.requested(), filter)
            {
                chat.move_window(window);
            }
        }
    }
}

/// A frame uses the log it drew from. A move can already be on its way, and the first batch
/// of a replacement can still be missing older rows. Leave that move alone until it fills.
fn wanted(
    log: &TranscriptLog,
    rows: Range<usize>,
    focus: Option<usize>,
    selected: Option<ItemId>,
    requested: Window,
    filter: Filter,
) -> Option<Window> {
    if requested.filter() != filter {
        // A diagnostic anchor can disappear when diagnostics are hidden.
        return Some(focus.map_or_else(|| latest(filter), |row| around(row, None, filter)));
    }
    if focus.is_none() && !requested.follows() {
        return Some(latest(filter));
    }
    if log.window() != Some(requested) || !log.complete() {
        return None;
    }
    if log.missing() {
        let row = focus?;
        return matches!(requested, Window::Around { .. }).then(|| around(row, None, filter));
    }
    // The first row can be present but start halfway through a message.
    let split = log.starts_partway().is_some_and(|row| rows.contains(&row));
    if !split && log.holds(rows) {
        return None;
    }
    let target = match focus {
        None => Window::Latest { count: MAX_ITEMS, filter },
        Some(row) => {
            // Repeatedly centering a split message on its first loaded block can evict the match.
            let found = selected.filter(|&id| log.item_row(id) == Some(row));
            around(row, found.or_else(|| log.row(row).and_then(Row::first).map(|item| item.order.id)), filter)
        }
    };
    (target != requested).then_some(target)
}

fn latest(filter: Filter) -> Window {
    Window::Latest { count: INITIAL_ITEMS, filter }
}

pub(super) fn around(row: usize, item: Option<ItemId>, filter: Filter) -> Window {
    let (before, after) = (MAX_SIDE, MAX_SIDE);
    match item {
        Some(item) => Window::Around { item, before, after, filter },
        None => Window::At { position: Position::of_row(row).place(), before, after, filter },
    }
}

#[cfg(test)]
mod tests {
    use Filter::{Conversation, Diagnostics};
    use protocol::model::{Place, Seq};

    use super::*;

    #[test]
    fn a_drag_over_unloaded_history_uses_place_and_a_loaded_anchor_keeps_its_member() {
        let item = ItemId { seq: Seq::new(30), member: 2 };
        assert!(matches!(around(0, None, Conversation), Window::At { position: Place::FIRST, .. }));
        assert!(
            matches!(around(9, Some(item), Diagnostics), Window::Around { item: held, filter: Diagnostics, .. } if held == item)
        );
    }

    #[test]
    fn scrolling_inside_the_buffer_including_the_live_tail_stays_local() {
        let document = protocol::client::reader::Document { chat: "chat".into(), child: None };
        let item = protocol::fixtures::item(Seq::new(20), protocol::client::reader::Body::Unknown);
        let log = TranscriptLog::from_items(&document, vec![item]);
        assert_eq!(wanted(&log, 5..21, Some(19), None, Window::LATEST, Conversation), None);
    }

    #[test]
    fn scrolling_back_fills_a_split_message_but_find_keeps_its_selected_block() {
        use protocol::client::reader::{Body, Document};
        use protocol::event::ContentBlock;

        let document = Document { chat: "chat".into(), child: None };
        let items = (520..=647).map(|member| {
            let body = Body::Assistant {
                message_id: Some("message".into()),
                model: None,
                first_index: Some(0),
                block: Some(ContentBlock::text("signal")),
            };
            let mut item = protocol::fixtures::item(Seq::FIRST, body);
            item.order.id.member = member;
            item
        });
        let log = TranscriptLog::from_items(&document, items.collect());
        let first = ItemId { seq: Seq::FIRST, member: 520 };
        let found = ItemId { seq: Seq::FIRST, member: 600 };
        let request = |selected| wanted(&log, 0..1, Some(0), selected, Window::LATEST, Conversation);

        assert_eq!(request(None), Some(around(0, Some(first), Conversation)));
        assert_eq!(request(Some(found)), Some(around(0, Some(found), Conversation)));
        assert_eq!(request(Some(ItemId { seq: Seq::new(2), member: 0 })), request(None));
    }

    #[test]
    fn toggling_diagnostics_replaces_even_a_pending_move_at_the_same_place() {
        let log = TranscriptLog::default();
        let all = latest(Diagnostics);
        assert_eq!(wanted(&log, 0..1, None, None, Window::LATEST, Diagnostics), Some(all));
        assert_eq!(wanted(&log, 0..1, None, None, all, Conversation), Some(Window::LATEST));
        let hidden = ItemId { seq: Seq::FIRST, member: 0 };
        let requested = around(0, Some(hidden), Diagnostics);
        assert_eq!(wanted(&log, 0..1, Some(0), None, requested, Conversation), Some(around(0, None, Conversation)));
    }

    #[test]
    fn returning_to_the_end_supersedes_a_pending_jump_even_before_the_first_batch() {
        let log = TranscriptLog::default();
        assert_eq!(wanted(&log, 0..1, None, None, around(100, None, Conversation), Conversation), Some(Window::LATEST));
        assert_eq!(wanted(&log, 0..1, None, None, Window::LATEST, Conversation), None);
        assert_eq!(wanted(&log, 0..1, Some(0), None, around(100, None, Conversation), Conversation), None);
    }
}
