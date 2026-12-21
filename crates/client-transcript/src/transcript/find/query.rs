use std::ops::Range;
use std::rc::Rc;

use bar::Bar;
use client_core::session_log::{Position, SessionLog};
use count::{At, Counts, Steps, Target};
use gpui_kit::{Context, Task, Window};
use protocol::client::reader::{Delivery, Item};
use protocol::find::Needle;
use protocol::find::transcript::TranscriptQuery;
use protocol::model::Seq;

use super::super::{Model, Transcript, TranscriptEvent};
use super::{bar, count};
use crate::find::{FindLook, Part};
use crate::folds::Fold;
use crate::reveal::Wanted;
use crate::rows::{Found, found_in_message, key_of};

pub(crate) enum Finding {
    Chat {
        bar: Bar,
        query: Option<Box<Query>>,
    },
    /// The palette names a message. The log decides which row draws it.
    Message {
        seq: Seq,
        row: usize,
        pending: Option<TranscriptQuery>,
    },
}

/// Each is new, so nothing found for one typed before is kept.
pub(crate) struct Query {
    pub(super) needle: Needle,
    pub(super) counts: Counts,
    /// Once a pass completes, loading a preview must not replace a whole item's count.
    pub(super) from_hub: bool,
    pub(super) counted: look::Counted,
    pub(super) through: Seq,
    pub(super) at: Option<At>,
    pub(super) loading: bool,
    /// Changes outside the event log, such as a revised proposal title.
    pub(super) changed: bool,
    saved: Seq,
    pub(super) steps: Option<Steps>,
    /// Dropping the query cancels the outstanding snapshot.
    pub(super) counting: Option<Task<()>>,
}

impl Query {
    pub(super) fn new(needle: Needle, through: Seq) -> Self {
        Self {
            needle,
            through,
            counted: look::Counted::Loaded,
            from_hub: false,
            counts: Counts::default(),
            at: None,
            loading: false,
            changed: false,
            saved: through,
            steps: None,
            counting: None,
        }
    }

    pub(super) fn needs_refresh(&self) -> bool {
        self.changed || self.saved > self.through
    }

    pub(super) fn found(&self) -> look::Found {
        let shown = self.at.and_then(|at| self.counts.place(at));
        look::Found { shown, total: self.counts.total(), counted: self.counted }
    }

    pub(super) fn replace_counts(&mut self, counts: Counts, log: &SessionLog, m: &Model) {
        self.from_hub = true;
        self.counts = counts;
        self.count_held(log, m, 0..usize::MAX);
    }

    pub(super) fn matches(&self, item: &Item, m: &Model) -> Vec<Found> {
        let mut matches = found_in_message(item, m, &self.needle);
        // An inline hit never points into a command preview. Its output has separate passages.
        if self.from_hub && ::transcript::chunked(item) && m.matched_output(item).is_none() {
            matches.retain(|found| found.id.1 != Part::Output);
        }
        matches
    }

    pub(super) fn count_held(&mut self, log: &SessionLog, m: &Model, changed: Range<usize>) {
        let short = !long_enough(&self.needle);
        for item in log.items() {
            let Some(row) = Position::of_place(item.order.position).row() else { continue };
            if !changed.contains(&row) || (!short && !complete(item)) {
                continue;
            }
            // The hub counts formatted JSON. Show original is a choice on this device.
            if self.from_hub
                && (m.folds.chosen(&key_of(item), Fold::Structured).is_none() || !included(item, self.through))
            {
                continue;
            }
            let count = if item.delivery == Delivery::Waiting {
                0
            } else {
                self.matches(item, m).iter().map(|found| found.matches).sum()
            };
            let title = m.proposal_answered_by(item).map(|p| p.current.number);
            self.counts.set_local(item.order, count, title);
        }
    }
}

/// A later result can change which parts of an earlier call are searchable.
pub(super) fn included(item: &Item, through: Seq) -> bool {
    item.order.id.seq <= through
        && item.reply.as_ref().is_none_or(|reply| reply.source.seq <= through)
        && item.invocations.last().is_none_or(|turn| turn.end.unwrap_or(turn.start).seq <= through)
        && item.dropped.is_none_or(|seq| seq <= through)
        && item.repeated_by.is_none()
        && item.paired.is_none()
        && item.delivery != Delivery::Waiting
}

/// A fully loaded command can still have clipped lines. The hub supplies
/// passages that the viewer wraps instead.
fn complete(item: &Item) -> bool {
    item.partials.is_empty() && !::transcript::chunked(item)
}

pub(super) fn whole(log: &SessionLog) -> bool {
    log.holds_every_event() && log.items().iter().all(|item| complete(item))
}

pub(super) fn long_enough(needle: &Needle) -> bool {
    needle.query().trim().chars().take(2).count() == 2
}

impl Transcript {
    /// Opens the find bar, or brings focus back to it with what's in it selected.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find_bar_open() {
            self.clear_match(cx);
            self.finding = Some(Finding::Chat { bar: Bar::new(window, cx), query: None });
        }
        if let Some(Finding::Chat { bar, .. }) = &self.finding {
            bar.focus(window, cx);
        }
        cx.notify();
    }

    pub(in crate::transcript) fn find_bar_open(&self) -> bool {
        matches!(self.finding, Some(Finding::Chat { .. }))
    }

    pub fn is_finding(&self) -> bool {
        self.finding.is_some()
    }

    pub fn find_says(&self) -> Option<String> {
        let Finding::Chat { query, .. } = self.finding.as_ref()? else { return None };
        Some(query.as_ref().map_or_default(|query| query.found().said()))
    }

    /// A call opened to show one stays open.
    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        if self.finding.take().is_none() {
            return;
        }
        self.clear_match(cx);
        cx.emit(TranscriptEvent::FindClosed);
        cx.notify();
    }

    pub(super) fn clear_match(&mut self, cx: &mut Context<Self>) {
        self.clear_output_match(cx);
        self.list.let_go();
        self.selection.reveal().done_with(Wanted::Match);
        let needle = self.query().map(|query| query.needle.clone());
        let reveal = self.selection.reveal().clone();
        self.model.borrow_mut().find = Rc::new(FindLook::new(needle, None, reveal, look::colors(cx)));
    }

    pub(crate) fn find_again(&mut self, cx: &mut Context<Self>) {
        let Some(Finding::Chat { bar, query }) = &mut self.finding else { return };
        *query = Needle::new(&bar.query(cx)).ok().map(|needle| Box::new(Query::new(needle, self.log.through())));
        self.clear_match(cx);
        self.search_document(cx);
        cx.notify();
    }

    pub(crate) fn restart_find(&mut self, cx: &mut Context<Self>) {
        if self.query().is_some() {
            self.find_again(cx);
        }
    }

    pub(crate) fn find_changed(&mut self) {
        if let Some(query) = self.query_mut() {
            query.changed = true;
        }
    }

    pub(crate) fn find_news(&mut self, log: &SessionLog) {
        let Some(Finding::Chat { query: Some(query), .. }) = &mut self.finding else { return };
        // Child messages advance the chat sequence but leave the main transcript alone.
        // A child's calls can also depend on reports recorded in the parent.
        if log.last() != self.log.last() || self.model.borrow().alone.is_some() {
            query.saved = log.through();
        }
        if !long_enough(&query.needle) && log.items() != self.log.items() {
            query.changed = true;
        }
    }

    pub(super) fn after_counting(&mut self, previous: Option<Target>, cx: &mut Context<Self>) {
        let Some(Finding::Chat { query: Some(query), .. }) = &mut self.finding else { return };
        let destination = if let Some(steps) = query.steps.take() {
            steps.destination(&query.counts)
        } else if let Some(at) = query.at {
            let kept = query.counts.kept(at);
            if kept == Some(at) && previous == query.counts.target(at) {
                cx.notify();
                return;
            }
            kept
        } else {
            first_match(&query.counts, self.list.top().row, query.counting.is_none(), &self.log)
        };
        if let Some(at) = destination {
            self.select(at, cx);
        } else {
            query.at = None;
            query.loading = false;
            self.clear_match(cx);
        }
        cx.notify();
    }

    pub(super) fn query(&self) -> Option<&Query> {
        let Finding::Chat { query, .. } = self.finding.as_ref()? else { return None };
        query.as_deref()
    }

    pub(super) fn query_mut(&mut self) -> Option<&mut Query> {
        let Finding::Chat { query, .. } = self.finding.as_mut()? else { return None };
        query.as_deref_mut()
    }
}

/// While the hub counts, only jump if every item between the top of the viewport
/// and this match has already been searched.
pub(super) fn first_match(counts: &Counts, top: usize, settled: bool, log: &SessionLog) -> Option<At> {
    let at = counts.first_from(top)?;
    if settled {
        return Some(at);
    }
    if at.row() < top || !log.holds(top..at.row()) || log.item(at.order.id).is_none() {
        return None;
    }
    let start = Position::of_row(top).place();
    if log.items().first().is_some_and(|item| item.order.position >= start && item.order.id.member > 0) {
        return None;
    }
    for item in log.items().iter().take_while(|item| item.order < at.order) {
        if item.order.position >= start && !complete(item) {
            return None;
        }
    }
    Some(at)
}
