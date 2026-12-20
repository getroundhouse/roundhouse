use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

use bar::Bar;
use client_core::session_log::{Position, Row, SessionLog};
use client_core::{OpenSession, Search, Searched};
use count::{At, Counts};
use gpui_kit::{Context, Task, Window};
use protocol::find::Needle;
use protocol::find::transcript::TranscriptQuery;
use protocol::model::Seq;

use super::super::{Model, Transcript, TranscriptEvent};
use super::{bar, count, stretch};
use crate::find::FindLook;
use crate::reveal::Wanted;
use crate::rows::{NEAR, found_in_row, rows_drawing, rows_to_count};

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
    pub(super) search: Search,
    pub(super) counts: Counts,
    /// Every event known to hold the needle: those the log holds that do, and those the hub named.
    pub(super) candidates: BTreeSet<Position>,
    pub(super) at: Option<At>,
    /// Whose row is loading, to show once it has.
    pub(super) going_to: Option<At>,
    /// Whether it's still to go to the first match, once it's known which it is.
    pub(super) first: bool,
    /// On another thread, since it can be a thousand events.
    pub(super) counting: Option<Task<()>>,
}

fn search(session: &OpenSession, log: &SessionLog, model: &Model, needle: Needle) -> Search {
    if model.diagnostics.is_some() { session.search_rendered(needle, NEAR, log) } else { session.search(needle, NEAR) }
}

impl Query {
    fn new(needle: Needle, search: Search) -> Self {
        Self {
            search,
            needle,
            counts: Counts::default(),
            candidates: BTreeSet::new(),
            at: None,
            going_to: None,
            first: true,
            counting: None,
        }
    }

    /// Whether every match is counted: once the hub has searched, or with the whole chat in the log if the hub wasn't
    /// asked or failed.
    pub(super) fn complete(&self, everything_held: bool) -> bool {
        match self.searched() {
            Searched::Done => true,
            Searched::Underway => false,
            Searched::TooShort | Searched::Failed => everything_held,
        }
    }

    pub(super) fn searched(&self) -> Searched {
        if self.counting.is_some() { Searched::Underway } else { self.search.searched() }
    }

    /// Only what the log holds is looked through when the hub wasn't asked or failed.
    pub(super) fn found(&self, everything_held: bool) -> look::Found {
        let counted = match self.searched() {
            _ if self.complete(everything_held) => look::Counted::All,
            Searched::Underway => look::Counted::Counting,
            Searched::Done | Searched::TooShort | Searched::Failed => look::Counted::Loaded,
        };
        let shown = self.at.and_then(|at| self.counts.place(at));
        look::Found { shown, total: self.counts.total(), counted }
    }
}

impl Transcript {
    /// Opens the find bar, or brings focus back to it with what's in it selected.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find_bar_open() {
            self.clear_match();
            self.finding = Some(Finding::Chat { bar: Bar::new(window, cx), query: None });
            self.list.out_of_date(0..1);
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
        let everything_held = self.log.holds_every_event();
        Some(query.as_ref().map_or_default(|query| query.found(everything_held).said()))
    }

    /// A call opened to show one stays open.
    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        if self.finding.take().is_none() {
            return;
        }
        self.clear_match();
        self.list.out_of_date(0..1);
        cx.emit(TranscriptEvent::FindClosed);
        cx.notify();
    }

    pub(super) fn clear_match(&self) {
        self.list.let_go();
        self.selection.reveal().done_with(Wanted::Match);
        self.model.borrow_mut().find = Rc::default();
    }

    pub(crate) fn find_again(&mut self, cx: &mut Context<Self>) {
        let Some(Finding::Chat { bar, query }) = &mut self.finding else { return };
        let needle = Needle::new(&bar.query(cx)).ok();
        let reveal = self.selection.reveal();
        reveal.done_with(Wanted::Match);
        *query = needle.clone().map(|needle| {
            let search = search(&self.session, &self.log, &self.model.borrow(), needle.clone());
            Box::new(Query::new(needle, search))
        });
        self.model.borrow_mut().find = Rc::new(FindLook::new(needle.clone(), None, reveal.clone(), look::colors(cx)));
        if let Some(needle) = needle {
            let (found, mut rows) = held_to_count(&self.log, &needle);
            self.model.borrow().add_diagnostic_matches(&self.log, &needle, 0..self.log.row_count(), &mut rows);
            if let Some(query) = self.query_mut() {
                query.candidates.extend(found);
            }
            self.count_rows(rows, cx);
        }
        self.after_counting(cx);
    }

    pub(crate) fn find_on_new_connection(&mut self) {
        let session = &self.session;
        let Some(Finding::Chat { query: Some(query), .. }) = &mut self.finding else { return };
        if query.search.searched() == Searched::Failed {
            query.search = search(session, &self.log, &self.model.borrow(), query.needle.clone());
        }
    }

    /// A row the log doesn't hold keeps what it was counted as.
    pub(super) fn count_rows(&mut self, rows: BTreeSet<usize>, cx: &mut Context<Self>) {
        let Some(needle) = self.query().map(|query| query.needle.clone()) else { return };
        let counted = {
            let m = self.model.borrow();
            count_held(&self.log, &m, &needle, rows)
        };
        if let Some(query) = self.query_mut() {
            for (row, count) in counted {
                query.counts.set(row, count);
            }
        }
        cx.notify();
    }

    /// Each event there that holds the needle, and each row there with matches, is counted again, and so is each row
    /// there that draws an event after them, such as a call whose result has just come.
    pub(crate) fn find_in_changes(&mut self, changed: Range<usize>, cx: &mut Context<Self>) {
        let Some(query) = self.query() else { return };
        let (found, mut rows) =
            changed_to_count(&self.log, (&query.needle, &query.candidates, &query.counts), changed.clone());
        self.model.borrow().add_diagnostic_matches(&self.log, &query.needle, changed, &mut rows);
        if let Some(query) = self.query_mut() {
            query.candidates.extend(found);
        }
        self.count_rows(rows, cx);
        self.after_counting(cx);
    }

    /// Counts what the search has found since, and says if the search failed.
    pub(crate) fn find_news(&mut self, cx: &mut Context<Self>) {
        let model = self.model.clone();
        let settled = self.log.settled_prompts();
        let Some(query) = self.query_mut() else { return };
        if query.counting.is_none()
            && let Some(stretch) = query.search.take()
        {
            let model = model.borrow();
            let diagnostics = model
                .diagnostics
                .as_ref()
                .map(|_| stretch::DiagnosticLabels { clock: look::local_clock(cx), snapshot: model.records.clone() });
            let known = stretch::Known { records: model.subagents.clone(), settled, diagnostics };
            query.counting = Some(Self::count_stretch(stretch, query.needle.clone(), known, cx));
        }
        if let Some(e) = query.search.take_error() {
            cx.emit(TranscriptEvent::Error(client_core::refusals::couldnt("find in the whole chat", &e)));
        }
        self.after_counting(cx);
    }

    /// The first is the first at or below the top of the chat, once nothing between the top and it can hold another:
    /// once every row there is held, or the search can't say more.
    pub(super) fn after_counting(&mut self, cx: &mut Context<Self>) {
        let top = self.list.top().row;
        let everything_held = self.log.holds_every_event();
        let log = self.log.clone();
        let Some(query) = self.query_mut() else { return };
        if query.first {
            let settled = query.complete(everything_held) || query.searched() != Searched::Underway;
            let first = first_match(&query.counts, top, settled, &log);
            if let Some(first) = first {
                query.first = false;
                self.select(first, cx);
            }
        } else if let Some(at) = query.at {
            query.at = query.counts.kept(at);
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

pub(super) fn held_to_count(log: &SessionLog, needle: &Needle) -> (Vec<Position>, BTreeSet<usize>) {
    let holding = log.loaded().filter(|event| needle.is_in_event(&event.body));
    let found: Vec<Position> = holding.map(Position::of).collect();
    let rows = found.iter().flat_map(|position| rows_to_count(log, *position)).collect();
    (found, rows)
}

/// The rows are those there with matches, those that draw the events there that hold it, and those of any events after
/// them that hold it and are drawn in a row there, such as a call's result in the call's row.
pub(super) fn changed_to_count(
    log: &SessionLog,
    (needle, candidates, counts): (&Needle, &BTreeSet<Position>, &Counts),
    changed: Range<usize>,
) -> (Vec<Position>, BTreeSet<usize>) {
    let mut rows: BTreeSet<usize> = counts.rows_in(changed.clone()).collect();
    let mut found = Vec::new();
    let end = Position::of_row(changed.end);
    for event in log.loaded_from(changed.start).take_while(|event| Position::of(event) < end) {
        let position = Position::of(event);
        if candidates.contains(&position) || needle.is_in_event(&event.body) {
            found.push(position);
            rows.extend(rows_to_count(log, position));
        }
    }
    let after = Position::of_rows(changed.end..changed.end + NEAR);
    for &position in candidates.range(after) {
        let drawn_here = || rows_drawing(log, position).iter().any(|row| changed.contains(row));
        if position.row().is_some_and(|row| is_loaded(log, row)) && drawn_here() {
            rows.extend(rows_to_count(log, position));
        }
    }
    (found, rows)
}

/// A row the log doesn't hold isn't counted here, and keeps what it was counted as.
pub(super) fn count_held(log: &SessionLog, m: &Model, needle: &Needle, rows: BTreeSet<usize>) -> Vec<(usize, usize)> {
    rows.into_iter()
        .filter(|row| is_loaded(log, *row))
        .map(|row| (row, found_in_row(log, m, needle, row).iter().map(|found| found.matches).sum()))
        .collect()
}

pub(super) fn first_match(counts: &Counts, top: usize, settled: bool, log: &SessionLog) -> Option<At> {
    match counts.rows().find(|row| *row >= top) {
        Some(row) if settled || log.holds(top..row) => Some(At { row, nth: 0 }),
        None if settled => counts.first_from(top),
        Some(_) | None => None,
    }
}

pub(super) fn is_loaded(log: &SessionLog, ix: usize) -> bool {
    matches!(log.row(ix), Row::Event(_))
}
