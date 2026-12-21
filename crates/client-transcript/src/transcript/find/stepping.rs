use std::rc::Rc;

use client_core::session_log::Position;
use gpui_kit::{Bounds, Context, Pixels, Window, point, size};
use protocol::client::reader::{Field, Item, ItemId, Part};
use protocol::find::transcript::TranscriptQuery;
use protocol::model::{Place, Seq};

use super::Finding;
use super::count::{At, Steps, Target};
use crate::find::{self, FindLook, Pattern, Spot};
use crate::reveal::Wanted;
use crate::rows::{Found, found_in_message};
use crate::texts::Of;
use crate::transcript::window::around;
use crate::transcript::{Model, Transcript};

impl Transcript {
    pub(in crate::transcript) fn selected_item(&self) -> Option<ItemId> {
        Some(self.query()?.at?.order.id)
    }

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
        let changed = query.needs_refresh();
        if let Some(steps) = &mut query.steps {
            steps.push(forward);
            steps.refresh |= changed;
        } else if changed || query.counting.is_some() {
            let mut steps = Steps::new(query.at, forward);
            // A step during the initial count can request one fresh pass.
            // Further steps join it, even if more messages arrive.
            steps.refresh = changed;
            query.steps = Some(steps);
            if query.counting.is_none() {
                return self.search_document(cx);
            }
        }
        let at = match &query.steps {
            Some(steps) => steps.destination(&query.counts),
            None => query.counts.step(query.at, forward),
        };
        if let Some(at) = at {
            self.select(at, cx);
        }
    }

    pub(super) fn select(&mut self, at: At, cx: &mut Context<Self>) {
        let Some(query) = self.query_mut() else { return };
        let Some(target) = query.counts.target(at) else { return };
        query.at = Some(at);
        query.loading = true;
        self.select_output_match(at.order.id, target.output.map(|output| output.range), cx);
        self.selection.reveal().done_with(Wanted::Match);
        self.go_on(cx);
        cx.notify();
    }

    pub(crate) fn find_read_failed(&mut self, cx: &mut Context<Self>) {
        if let Some(query) = self.query_mut() {
            if !query.loading {
                return;
            }
            query.loading = false;
            query.changed = true;
        } else if matches!(self.finding, Some(Finding::Message { pending: Some(_), .. })) {
            self.finding = None;
        } else {
            return;
        }
        self.clear_match(cx);
        cx.notify();
    }

    /// Load the message itself first. A prompt can be taken pages later, even after the preview
    /// opened, so the chat decides where to show it.
    pub fn go_to_message(&mut self, seq: Seq, place: Place, needle: TranscriptQuery, cx: &mut Context<Self>) {
        let Some(row) = Position::of_place(place).row() else { return };
        self.finding = Some(Finding::Message { seq, row, pending: Some(needle) });
        self.clear_match(cx);
        self.list.hold_at(row);
        if self.log.item_of(seq).is_none() {
            self.session.move_window(around(row, Some(ItemId { seq, member: 0 }), self.window_filter()));
        }
        self.go_on(cx);
        cx.notify();
    }

    pub(crate) fn go_on(&mut self, cx: &mut Context<Self>) {
        if matches!(self.finding, Some(Finding::Message { .. })) {
            return self.show_message(cx);
        }
        let Some(query) = self.query().filter(|query| query.loading) else { return };
        // The count can arrive before the live window has applied the same save.
        if self.log.through() < query.through {
            return;
        }
        let Some(at) = query.at else { return };
        let Some(target) = query.counts.target(at) else { return };
        if !self.ready(at, target, cx) {
            return;
        }
        let Some(item) = self.log.item(at.order.id) else { return };
        let Some(query) = self.query() else { return };
        let needle = query.needle.clone();
        let found = query.matches(item, &self.model.borrow());
        let Some((found, nth)) = locate(&found, target) else {
            self.find_read_failed(cx);
            return;
        };
        self.list.let_go();
        if let Some(query) = self.query_mut() {
            query.loading = false;
        }
        self.mark_match(at.row(), found, nth, needle, cx);
        self.reveal_match(at.row(), at.order.id.seq, cx);
    }

    fn show_message(&mut self, cx: &mut Context<Self>) {
        let filter = self.window_filter();
        let Some(Finding::Message { seq, row, pending }) = &mut self.finding else { return };
        if !self.list.is_holding() {
            if pending.is_some() {
                self.finding = None;
            }
            return;
        }
        let seq = *seq;
        if self.log.item_of(seq).is_none() {
            if self.log.missing() && self.log.window() == Some(self.session.requested()) {
                self.session.move_window(around(*row, None, filter));
                self.finding = None;
                self.clear_match(cx);
            }
            return;
        }
        let Some(target) = self.log.row_drawing(seq) else { return };
        // Keep the jump until the reader scrolls. A waiting prompt can move to a different row.
        if pending.is_none() && *row == target {
            return;
        }
        *row = target;
        self.list.hold_at(target);
        if target != self.log.row_count() && self.log.item_at(target).is_none() {
            return;
        }
        if let Some(needle) = pending.take() {
            let items = self.log.items().iter().filter(|item| item.order.id.seq == seq);
            for item in items {
                if let Some(partial) = item.partials.iter().find(|p| p.field == Field::Body) {
                    let part = Part {
                        document: self.session.document(),
                        item: item.order.id,
                        field: partial.field,
                        version: partial.version,
                    };
                    *pending = Some(needle);
                    self.read_output(part, cx);
                    return;
                }
                let found = found_in_message(item, &self.model.borrow(), &needle);
                if let Some(found) = found.first() {
                    self.mark_match(target, found, 0, needle, cx);
                    break;
                }
            }
        }
        if self.model.borrow().find.here.is_some() {
            self.reveal_match(target, seq, cx);
        }
    }

    fn ready(&mut self, at: At, target: Target, cx: &mut Context<Self>) -> bool {
        let current = self.log.window() == Some(self.session.requested());
        let id = at.order.id;
        let Some(item) = self.log.item(id).filter(|_| current) else {
            if self.log.missing() && current {
                self.find_read_failed(cx);
                return false;
            }
            self.list.hold_at(at.row());
            self.session.move_window(around(at.row(), Some(id), self.window_filter()));
            return false;
        };
        // Batches arrive newest first. Earlier blocks in this same row change the match's
        // vertical position, so reveal it once the start of the row has stopped moving.
        if !self.log.complete()
            && self
                .log
                .items()
                .first()
                .is_some_and(|first| first.order.position == at.order.position && first.order.id.member > 0)
        {
            return false;
        }
        let valid = item.order == at.order
            && self.query().is_some_and(|q| super::query::included(item, q.through))
            && current_version(item, &self.model.borrow(), target);
        if !valid {
            self.find_read_failed(cx);
            return false;
        }
        if let Some(output) = target.output {
            if self.model.borrow().matched_output(item).is_some() {
                return true;
            }
            let part =
                Part { document: self.session.document(), item: id, field: Field::Output, version: output.version };
            self.read_output_at(part, output.range, cx);
            return false;
        }
        if self.query().is_some_and(|query| super::query::long_enough(&query.needle))
            && let Some(partial) = item.partials.iter().find(|p| !item.command_output() || p.field != Field::Output)
        {
            let part =
                Part { document: self.session.document(), item: id, field: partial.field, version: partial.version };
            self.read_output(part, cx);
            return false;
        }
        true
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

    fn reveal_match(&self, row: usize, seq: Seq, cx: &mut Context<Self>) {
        let of = if row == self.log.row_count() { Of::Tail } else { Of::Event(self.log.drawing_seq(seq)) };
        self.selection.reveal().want(Wanted::Match, of);
        cx.notify();
    }
}

pub(super) fn current_version(item: &Item, m: &Model, target: Target) -> bool {
    if let Some(revision) = target.title {
        return m.proposal_answered_by(item).is_some_and(|p| p.current.number == revision);
    }
    target.output.is_none_or(|output| item.version(Field::Output) == Some(output.version))
}

pub(super) fn locate(texts: &[Found], target: Target) -> Option<(&Found, usize)> {
    let mut nth = target.nth;
    for found in texts {
        if target.output.is_some() && found.id.1 != find::Part::Output {
            continue;
        }
        if nth < found.matches {
            return Some((found, nth));
        }
        nth -= found.matches;
    }
    None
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
