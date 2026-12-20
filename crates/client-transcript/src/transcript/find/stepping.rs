use std::rc::Rc;

use client_core::session_log::Row;
use gpui_kit::{Bounds, Context, Pixels, Window, point, size};
use protocol::find::transcript::TranscriptQuery;
use protocol::model::{Place, Seq};

use super::count::At;
use super::{Finding, is_loaded};
use crate::find::{FindLook, Pattern, Spot};
use crate::reveal::Wanted;
use crate::rows::{Found, found_in_message, found_in_row};
use crate::texts::Of;
use crate::transcript::Transcript;

impl Transcript {
    /// With the bar closed, it opens it. With typing not yet looked for, it looks for it now, and shows the first
    /// match.
    pub fn find_next(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find_bar_open() {
            return self.open_find(window, cx);
        }
        if self.typing(cx) {
            return self.find_again(cx);
        }
        let Some(query) = self.query_mut() else { return };
        // Going anywhere is going there instead of to the first.
        query.first = false;
        let next = if forward { query.counts.next(query.at) } else { query.counts.previous(query.at) };
        if let Some(at) = next {
            self.select(at, cx);
        }
    }

    pub(super) fn select(&mut self, at: At, cx: &mut Context<Self>) {
        let Some(query) = self.query_mut() else { return };
        query.at = Some(at);
        query.going_to = Some(at);
        if is_loaded(&self.log, at.row) {
            self.show(at, cx);
        } else {
            // Drawing its row asks for its page, and the log says once it's here.
            self.list.go_to_row(at.row);
        }
        cx.notify();
    }

    /// Load the message itself first. A prompt can be taken pages later, even after the preview
    /// opened, so the chat decides where to show it.
    pub fn go_to_message(&mut self, seq: Seq, place: Place, needle: TranscriptQuery, cx: &mut Context<Self>) {
        let Some(row) = client_core::session_log::Position::of_place(place).row() else { return };
        self.clear_match();
        self.finding = Some(Finding::Message { seq, row, pending: Some(needle) });
        self.list.hold_at(row);
        self.go_on(cx);
        cx.notify();
    }

    pub(crate) fn go_on(&mut self, cx: &mut Context<Self>) {
        if let Some(Finding::Message { seq, row, pending }) = &mut self.finding {
            if !self.list.is_holding() {
                if pending.is_some() {
                    self.finding = None;
                }
                return;
            }
            let Row::Event(event) = self.log.row(*row) else {
                self.list.hold_at(*row);
                return;
            };
            if event.seq != *seq {
                self.finding = None;
                self.clear_match();
                return;
            }
            let Some(target) = self.log.row_drawing(*seq) else { return };
            self.list.hold_at(target);
            if target != self.log.row_count() && !is_loaded(&self.log, target) {
                return;
            }
            if let Some(needle) = pending.take() {
                let texts = found_in_message(&self.log, &self.model.borrow(), &needle, event);
                if let Some(found) = texts.first() {
                    self.mark_match(target, found, 0, needle, cx);
                }
            }
            // Even a settled prompt can scroll out of sight if the list starts following the end
            // before the subscription delivers the rest of the advertised history.
            if self.log.last().row().is_some_and(|last| is_loaded(&self.log, last)) {
                self.list.let_go();
                if self.model.borrow().find.here.is_some() {
                    self.reveal_match(target, cx);
                }
            }
            return;
        }
        let Some(at) = self.query().and_then(|query| query.going_to) else { return };
        if is_loaded(&self.log, at.row) {
            self.show(at, cx);
        }
    }

    fn show(&mut self, at: At, cx: &mut Context<Self>) {
        let Some(Finding::Chat { query: Some(query), .. }) = &mut self.finding else { return };
        query.going_to = None;
        let needle = query.needle.clone();
        let texts = {
            let m = self.model.borrow();
            found_in_row(&self.log, &m, &needle, at.row)
        };
        let spots: Vec<(&Found, usize)> =
            texts.iter().flat_map(|found| (0..found.matches).map(move |nth| (found, nth))).collect();
        // The row draws a different number of matches now that it's loaded, such as when it was counted from a stretch
        // that didn't have a subagent's work in it.
        if query.counts.place(at).is_none() || spots.len() != query.counts.of(at.row) {
            query.counts.set(at.row, spots.len());
            match query.counts.kept(at) {
                Some(kept) if kept != at => return self.select(kept, cx),
                Some(_) => {}
                None => {
                    query.at = None;
                    return cx.notify();
                }
            }
        }
        let Some((found, nth)) = spots.get(at.nth).copied() else { return };
        self.mark_match(at.row, found, nth, needle, cx);
        self.reveal_match(at.row, cx);
    }

    fn mark_match(
        &mut self,
        row: usize,
        found: &Found,
        nth: usize,
        needle: impl Pattern + 'static,
        cx: &mut Context<Self>,
    ) {
        let spot = Spot { text: found.id.clone(), nth };
        let reveal = self.selection.reveal().clone();
        {
            let mut m = self.model.borrow_mut();
            for (key, fold) in &found.opens {
                m.choose_fold(key.clone(), *fold, true, &self.list);
            }
            let mut find = FindLook::new(Some(needle), Some(spot), reveal, look::colors(cx));
            find.only_here = matches!(self.finding, Some(Finding::Message { .. }));
            m.find = Rc::new(find);
        }
        // What it opened makes its row taller.
        self.list.out_of_date(row..row + 1);
    }

    fn reveal_match(&self, row: usize, cx: &mut Context<Self>) {
        // What scrolls the chat goes to its row first, if it doesn't show, as the next frame starts.
        let of = match self.log.row(row) {
            Row::Event(event) => Of::Event(event.seq),
            Row::Unloaded => Of::Tail,
        };
        self.selection.reveal().want(Wanted::Match, of);
        cx.notify();
    }
}

/// What's below Find's bar while it's `open`, since the bar hides the chat's top, but at most half of it.
pub(in crate::transcript) fn in_view(open: bool, visible: Bounds<Pixels>) -> Bounds<Pixels> {
    if !open {
        return visible;
    }
    let under = look::FindBar::bottom().min(visible.size.height / 2.0);
    Bounds::new(
        point(visible.origin.x, visible.origin.y + under),
        size(visible.size.width, visible.size.height - under),
    )
}
