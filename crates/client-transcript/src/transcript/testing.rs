use std::sync::Arc;

use client_core::transcript_log::{Position, PromptState, TranscriptLog};
use gpui_kit::{Bounds, Context, Pixels, Window};
use protocol::capability::setup::ServerName;
use protocol::client::reader::{Body, Document, Item};
use protocol::event::{ChatEvent, EventBody};
use protocol::model::{AttachmentId, Seq};

use super::Transcript;
use crate::attachments::Loaded;

impl Transcript {
    pub fn picture_unreadable(&self, id: &AttachmentId) -> bool {
        matches!(self.model.borrow().pictures.get(id), Some(Loaded::Unreadable))
    }

    /// A filtered status can advance the reader without adding a visible row.
    pub fn has_saved(&self, event: Seq, through: Seq) -> bool {
        self.reader.read(|log| log.complete() && log.through() >= through && log.item_of(event).is_some())
    }

    pub fn loaded_events(&self) -> usize {
        self.log.loaded_events()
    }

    /// UI tests inspect the messages the list has caught up with, including every loaded block.
    pub fn loaded_test_events(&self) -> Vec<ChatEvent> {
        let document = self.reader.document();
        events(&document, self.log.loaded_items()).collect()
    }

    /// Newest last.
    pub fn open_approvals(&self) -> Vec<ChatEvent> {
        let document = self.reader.document();
        self.log.open_requests().into_iter().map(|item| item.event(&document)).collect()
    }

    /// The event at `row` in the chat's log, which can be ahead of what the transcript draws until it hears the log
    /// has changed.
    pub fn event_at(&self, row: usize) -> Option<ChatEvent> {
        let document = self.reader.document();
        self.reader.read(|log| events(&document, log.row(row)?.items()).next())
    }

    /// The chat's log as it was when the transcript last caught up with it. So a test that waits for a row to be
    /// drawn waits with this.
    pub fn drawn_event_at(&self, row: usize) -> Option<ChatEvent> {
        events(&self.reader.document(), self.log.row(row)?.items()).next()
    }

    /// `None` for one the transcript doesn't follow.
    pub fn event_row(&self, event: &ChatEvent) -> Option<usize> {
        let followed = event.subagent == self.model.borrow().alone;
        followed.then(|| Position::of_place(event.place).row()).flatten()
    }

    pub fn prompt_state_at(&self, row: usize) -> Option<PromptState> {
        self.reader.read(|log| {
            let item = log.row(row)?.first()?;
            matches!(item.body, Body::UserPrompt { .. }).then(|| item.into())
        })
    }

    pub fn retry_offered_at(&self) -> Option<Seq> {
        self.model.borrow().retry_at
    }

    pub fn server_shown(&self, server: &ServerName) -> String {
        self.model.borrow().tool_servers.shown(server).to_string()
    }

    pub fn streaming_text(&self) -> String {
        self.reader.read(|log| log.tail().messages.iter().flat_map(|m| &m.blocks).map(|b| b.text.as_str()).collect())
    }

    /// This can be ahead of the list, which is told of them as the transcript catches up with the log.
    pub fn loaded_rows(&self) -> usize {
        self.reader.read(|log| 1 + log.loaded_rows().iter().map(ExactSizeIterator::len).sum::<usize>())
    }

    /// Whether all batches for the last move and the visible rows' full texts have reached the list.
    pub fn window_ready(&self) -> bool {
        self.current_window() && !self.passages.reading()
    }

    /// Whether all the chat follows has arrived, though the last of it may not have reached the list yet.
    pub fn all_arrived(&self) -> bool {
        self.reader.active().is_some_and(|reader| reader.caught_up())
    }

    /// Whether every long text is parsed. Until then the chat's height isn't settled.
    pub fn long_texts_parsed(&self) -> bool {
        self.texts.all_parsed()
    }

    /// What's still loading, for a test whose wait for its rows timed out to say.
    pub fn loading(&self) -> String {
        let log = self.reader.read(TranscriptLog::loading);
        format!("{log}; {} long texts are being parsed", self.texts.still_parsing())
    }

    pub fn all_as_copied(&self) -> String {
        self.selection.all_as_copied()
    }

    /// What a copy of the selection would hold, which a test can read while a drag is still going.
    pub fn as_copied(&self) -> String {
        self.selection.as_copied()
    }

    /// Starts a frame, for a test that then draws its rows one at a time with [`Transcript::draw_row_in_this_frame`],
    /// so the log can change between them.
    pub fn start_a_frame(&mut self) {
        self.texts.new_frame();
    }

    /// Nothing else is drawn.
    pub fn draw_row_in_this_frame(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.frame_rows(look::LineText::new(window, cx), cx);
        row(ix, window, cx);
    }

    pub fn selected_end_in_sight(&self) -> Option<bool> {
        self.selection.end_in(super::find::in_view(self.find_bar_open(), self.list.viewport()))
    }

    pub fn kept_texts(&self) -> Vec<String> {
        self.texts.sources()
    }

    pub fn drawn_leaf_bounds(&self) -> Vec<Bounds<Pixels>> {
        self.selection.drawn_leaf_bounds()
    }
}

fn events(document: &Document, items: &[Arc<Item>]) -> impl Iterator<Item = ChatEvent> {
    items.chunk_by(|a, b| a.order.id.seq == b.order.id.seq).map(|group| {
        let mut event = group[0].event(document);
        event.place = group[0].order.position;
        if let EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } = &mut event.body {
            blocks.extend(group[1..].iter().filter_map(|item| item.block().cloned()));
        }
        event
    })
}

#[cfg(test)]
mod tests {
    use protocol::event::ContentBlock;
    use protocol::fixtures::item;
    use protocol::model::Place;

    use super::*;

    #[test]
    fn a_window_starting_mid_message_keeps_every_loaded_block_and_its_first_index() {
        let document = Document { chat: "chat".into(), child: Some("child".into()) };
        let block = |member, text: &str| {
            let body = Body::Assistant {
                message_id: Some("answer".into()),
                model: None,
                first_index: Some(2),
                block: Some(ContentBlock::text(text)),
            };
            let mut result = item(Seq::new(30), body);
            result.order.id.member = member;
            result.order.position = Place::new(3);
            Arc::new(result)
        };
        let next = Arc::new(item(Seq::new(31), Body::Unknown));
        let items = [block(4, "First"), block(5, "Last"), next];

        let loaded: Vec<_> = events(&document, &items).collect();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].subagent, document.child);
        assert_eq!(loaded[0].place, Place::new(3));
        let EventBody::Assistant { first_index, blocks, .. } = &loaded[0].body else { panic!() };
        assert_eq!(*first_index, Some(6));
        assert!(matches!(&blocks[..], [ContentBlock::Text { text: a, .. }, ContentBlock::Text { text: b, .. }]
            if a == "First" && b == "Last"));
        assert_eq!(loaded[1].seq, Seq::new(31));
    }
}
