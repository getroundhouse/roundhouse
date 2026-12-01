#![cfg(test)]

use gpui_kit::base::Scrollbar;
use gpui_kit::component::Theme;
use gpui_kit::{App, AppContext as _, Bounds, Pixels, Window};
use protocol::event::{ContentBlock, EventBody, SessionEvent};
use protocol::model::{Seq, SessionStatus};

use super::Ui;

/// The kit paints the thumb without registering a test element, so it's read from the last frame at the right edge of
/// the transcript, in the theme's full thumb fill under Reduce Motion.
pub(crate) fn scrollbar_thumb_is_painted(window: &Window, viewport: Bounds<Pixels>, cx: &App) -> bool {
    let theme = Theme::global(cx);
    let fills = [theme.tokens.scrollbar_thumb.into(), theme.tokens.scrollbar_thumb_hover.into()];
    let scale = window.scale_factor();
    let left = (viewport.right() - Scrollbar::width()).scale(scale);
    let viewport = viewport.scale(scale);
    window.painted_quads().iter().any(|quad| {
        let bounds = quad.bounds.intersect(&quad.content_mask.bounds);
        fills.contains(&quad.background) && bounds.left() >= left && !bounds.intersect(&viewport).is_empty()
    })
}

impl Ui<'_> {
    /// They can be behind the session's log by what the transcript hasn't caught up with yet.
    pub(crate) fn events(&self) -> Vec<SessionEvent> {
        let Some(transcript) = self.transcript() else { return Vec::new() };
        self.cx.read_entity(&transcript, |t, _| (0..t.row_count()).filter_map(|row| t.drawn_event_at(row)).collect())
    }

    /// A page changes the session's height in three goes: as its rows in the window are measured, as the rest are, a
    /// few to a frame, and as each long text in it is parsed. So where the list is before then isn't where it stays.
    #[track_caller]
    pub(crate) fn wait_for_the_chat_to_settle(&mut self) {
        let Some(transcript) = self.transcript() else { return };
        let settled = |ui: &mut Self| {
            ui.settle(super::motion::A_FRAME);
            ui.cx.read_entity(&transcript, |t, _| t.list().rows_to_measure() == 0 && t.long_texts_parsed())
        };
        let loading = |ui: &mut Self| ui.cx.read_entity(&transcript, |t, _| t.loading());
        self.wait_saying("the chat to settle", settled, loading);
    }

    /// Whether it's loaded or not. It has to be one of the agent's own events.
    pub(crate) fn row_of(&self, event: &SessionEvent) -> usize {
        let transcript = self.transcript().unwrap();
        let row = self.cx.read_entity(&transcript, |t, _| t.event_row(event));
        row.unwrap_or_else(|| panic!("the chat doesn't follow {event:?}"))
    }

    pub(crate) fn assistant_text(&self) -> String {
        let mut text = String::new();
        for event in self.events() {
            if let EventBody::Assistant { blocks, .. } = &event.body {
                for block in blocks {
                    if let ContentBlock::Text { text: t, .. } = block {
                        text.push_str(t);
                    }
                }
            }
        }
        text
    }

    /// A line that's clicked open stays where it is in the window, so what it opened to can run on past the bottom.
    pub(crate) fn keep_to_the_end(&mut self) {
        let transcript = self.transcript().unwrap();
        self.cx.update_entity(&transcript, |t, cx| {
            t.list().go_to_latest();
            cx.notify();
        });
    }

    pub(crate) fn session_status(&self) -> Option<SessionStatus> {
        let pane = self.pane()?;
        self.cx.read_entity(&pane, |p, _| p.session().map(|s| s.status))
    }

    /// The chat's status comes on the hub's feed, apart from its events, so it can be idle before the last of the turn
    /// is drawn.
    #[track_caller]
    pub(crate) fn wait_idle_with(&mut self, what: &str, mut text: impl FnMut(&str) -> bool) {
        self.wait(what, |ui| {
            ui.session_status() == Some(SessionStatus::Idle) && ui.turn_drawn_to_its_end() && text(&ui.assistant_text())
        });
    }

    /// Waits for a turn newer than `before` to end, so a wait after sending a prompt can't match the previous turn's
    /// `Idle` status.
    #[track_caller]
    pub(crate) fn wait_for_turn_after(&mut self, before: Option<Seq>) {
        self.wait("the turn to end", |ui| {
            ui.session_status() == Some(SessionStatus::Idle) && ui.reply_seq() > before && ui.turn_drawn_to_its_end()
        });
    }

    /// The record and the events come apart, so an earlier turn's end can be drawn while the record has moved on, so
    /// it's the end the record names, by its `seq`, as the transcript itself compares against.
    pub(crate) fn turn_drawn_to_its_end(&self) -> bool {
        let Some(newest) = self.reply_seq() else { return false };
        let events = self.events();
        let Some(ended) = events.iter().position(|event| event.seq == newest) else { return false };
        let said = events.iter().rposition(|event| matches!(event.body, EventBody::Assistant { .. }));
        said.is_none_or(|said| said < ended)
    }

    pub(crate) fn reply_seq(&self) -> Option<Seq> {
        let pane = self.pane()?;
        self.cx.read_entity(&pane, |p, _| p.session().map(|s| s.reply_seq))
    }
}
