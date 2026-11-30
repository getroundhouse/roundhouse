//! The chat's scrollbar, which shows for two seconds after the chat scrolls, by the wall clock, which the gallery
//! can't hold still. A picture taken sooner would show it or not by how fast it was taken, so one whose frame takes it
//! in is taken again once it has faded. A step that scrolls something else, such as a page of Settings, waits for its
//! scrollbar to fade the same way.

use std::time::{Duration, Instant};

use gpui_kit::base::ScrollbarHandle as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{EntityId, Pixels, ScrollDelta, point, px};

use super::picture::Capture;
use super::{Driver, TIMEOUT, selected_pane};
use crate::gallery::frame;
use crate::gallery::steps::Screen;

/// Longer than the kit's scrollbar shows after a scroll, two seconds, and then takes to fade.
const LONGER_THAN_IT_SHOWS: Duration = Duration::from_secs(3);

/// Where the chat showing was scrolled to when the last frame was drawn, and when that last changed, as the kit's
/// scrollbar sees it.
#[derive(Default)]
pub(super) struct ChatScroll {
    chat: Option<EntityId>,
    offset: Pixels,
    changed: Option<Instant>,
}

impl Driver {
    /// Takes a new picture if the frame could have caught the chat's scrollbar.
    pub(super) fn without_the_chats_scrollbar(&mut self, screen: &Screen, mut capture: Capture) -> Capture {
        let deadline = Instant::now() + TIMEOUT;
        while capture.problem.is_none() && self.may_show_the_chats_scrollbar(screen, &capture) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero()
                || !waiting::thread::up_to(left, || {
                    let draw_started = self.frame();
                    !self.chat.scrolled_lately_at(draw_started)
                })
            {
                capture.problem = Some(format!("timed out after {TIMEOUT:?} waiting for the chat's scrollbar to fade"));
                break;
            }
            capture = self.settle();
        }
        capture
    }

    fn may_show_the_chats_scrollbar(&mut self, screen: &Screen, capture: &Capture) -> bool {
        // The scrollbar can fade between drawing the frame and reading its pixels back.
        self.chat.scrolled_lately_at(capture.draw_started)
            && self
                .cx
                .update_window(self.handle, |_, window, _| {
                    frame::shows_the_chats_scrollbar(&screen.frame, window, &capture.image)
                })
                .expect("find the chat's scrollbar in the gallery frame")
    }

    /// Scrolls what has the ID `id` as far down as it goes, as the wheel would, and waits for the scrollbar that shows
    /// for a while after, by the wall clock, to fade, so the picture is the same however fast it was taken.
    pub(super) fn scroll_to_the_end(&mut self, id: &'static str) {
        self.frame();
        let down = ScrollDelta::Pixels(point(px(0.), px(-10_000.)));
        self.cx.update_window(self.handle, |_, window, cx| window.scroll(id, down, cx)).unwrap();
        let scrolled = Instant::now();
        waiting::thread::until(TIMEOUT, "the wall clock stopped", || {
            self.frame();
            scrolled.elapsed() >= LONGER_THAN_IT_SHOWS
        });
    }

    /// Notes when the chat showing scrolled, as its scrollbar would: each chat's starts at the top, so one first
    /// drawn scrolled down to its latest row has scrolled, even by a point.
    pub(super) fn note_where_the_chat_is(&mut self) {
        let view = self.view.clone();
        let showing = self.cx.update(|cx| {
            let transcript = selected_pane(view.read(cx))?.read(cx).transcript()?;
            let offset = transcript.read(cx).list().offset().y;
            Some((transcript.entity_id(), offset))
        });
        let (chat, offset) = showing.map_or((None, px(0.)), |(chat, offset)| (Some(chat), offset));
        let before = if chat == self.chat.chat { self.chat.offset } else { px(0.) };
        if offset != before {
            self.chat.changed = Some(Instant::now());
        }
        (self.chat.chat, self.chat.offset) = (chat, offset);
    }
}

impl ChatScroll {
    fn scrolled_lately_at(&self, draw_started: Instant) -> bool {
        self.changed.is_some_and(|changed| draw_started.saturating_duration_since(changed) < LONGER_THAN_IT_SHOWS)
    }
}

#[test]
fn the_scrollbar_can_show_in_a_frame_read_back_after_it_faded() {
    let scrolled_at = Instant::now();
    let chat = ChatScroll { changed: Some(scrolled_at), ..Default::default() };
    let draw_started = scrolled_at + Duration::from_secs(1);
    let read_back = scrolled_at + LONGER_THAN_IT_SHOWS;

    assert!(chat.scrolled_lately_at(draw_started));
    assert!(!chat.scrolled_lately_at(read_back));
}
