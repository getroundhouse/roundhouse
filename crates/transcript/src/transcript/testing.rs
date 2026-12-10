use client_core::session_log::{Position, PromptState, Row, SessionLog};
use gpui_kit::{Bounds, Context, Pixels, Window};
use protocol::capability::setup::ServerName;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{AttachmentId, PromptLine, Seq};

use super::{Transcript, rows_and_loaded};
use crate::attachments::Loaded;

impl Transcript {
    pub fn picture_unreadable(&self, id: &AttachmentId) -> bool {
        matches!(self.model.borrow().pictures.get(id), Some(Loaded::Unreadable))
    }

    /// The event at `row` in the session's log, which can be ahead of what the transcript draws until it hears the log
    /// has changed.
    pub fn event_at(&self, row: usize) -> Option<SessionEvent> {
        self.session.read(|log| event(log, row))
    }

    /// The session's log as it was when the transcript last caught up with it. So a test that waits for a row to be
    /// drawn waits with this.
    pub fn drawn_event_at(&self, row: usize) -> Option<SessionEvent> {
        event(&self.log, row)
    }

    /// `None` for one the transcript doesn't follow.
    pub fn event_row(&self, event: &SessionEvent) -> Option<usize> {
        let followed = event.subagent == self.model.borrow().alone;
        followed.then(|| Position::of(event).row()).flatten()
    }

    pub fn prompt_row(&self, line: &PromptLine) -> usize {
        self.session.read(|log| log.prompt_row(line))
    }

    pub fn prompt_state_at(&self, row: usize) -> Option<PromptState> {
        self.session.read(|log| match log.row(row) {
            Row::Event(event) if matches!(event.body, EventBody::UserPrompt { .. }) => {
                Some(log.prompt_state(event.seq))
            }
            Row::Event(_) | Row::Unloaded => None,
        })
    }

    pub fn retry_offered_at(&self) -> Option<Seq> {
        self.model.borrow().retry_at
    }

    pub fn server_shown(&self, server: &ServerName) -> String {
        self.model.borrow().tool_servers.shown(server).to_string()
    }

    pub fn streaming_text(&self) -> String {
        self.session.read(|log| log.tail().messages.iter().flat_map(|m| &m.blocks).map(|b| b.text.as_str()).collect())
    }

    /// This can be ahead of the list, which is told of them as the transcript catches up with the log.
    pub fn loaded_rows(&self) -> usize {
        self.session.read(|log| rows_and_loaded(log).1.iter().map(ExactSizeIterator::len).sum())
    }

    /// Whether every long text is parsed. Until then the session's height isn't settled.
    pub fn long_texts_parsed(&self) -> bool {
        self.texts.all_parsed()
    }

    /// What's still loading, for a test whose wait for its rows timed out to say.
    pub fn loading(&self) -> String {
        let log = self.session.read(SessionLog::loading);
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
        self.selection.end_in(super::find::in_view(self.finding.is_some(), self.list.viewport()))
    }

    pub fn kept_texts(&self) -> Vec<String> {
        self.texts.sources()
    }

    pub fn drawn_leaf_bounds(&self) -> Vec<Bounds<Pixels>> {
        self.selection.drawn_leaf_bounds()
    }
}

fn event(log: &SessionLog, row: usize) -> Option<SessionEvent> {
    match log.row(row) {
        Row::Event(event) => Some(event.clone()),
        Row::Unloaded => None,
    }
}
