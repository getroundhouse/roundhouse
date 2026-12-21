use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use protocol::client::reader::{Body, Document, Item, Order, Writing};
use protocol::client::window::{Change, Delta, Window};
use protocol::model::{Place, Seq};
use rrpc::{Error, Result};

use super::items::Items;
use super::log::Fill;
use super::{Position, SessionLog};

impl SessionLog {
    /// A page in display order, including any gaps left by filtering.
    pub fn from_items(document: &Document, items: Vec<Item>) -> Self {
        let mut log = Self::new(items.last().map_or_default(|i| i.order.position));
        log.window = Some(Window::LATEST);
        log.fill = Fill::Complete;
        log.install(document, items.into_iter().map(Arc::new).collect());
        log
    }

    pub fn window(&self) -> Option<Window> {
        self.window
    }

    pub fn through(&self) -> Seq {
        self.through
    }

    /// All requested batches have arrived. Items can still lie beyond either edge.
    pub fn complete(&self) -> bool {
        self.fill != Fill::Loading
    }

    pub fn missing(&self) -> bool {
        self.fill == Fill::Missing
    }

    pub fn earlier(&self) -> bool {
        self.earlier
    }

    pub fn later(&self) -> bool {
        self.later
    }

    fn occupied(&self) -> impl Iterator<Item = usize> {
        self.items()
            .chunk_by(|a, b| a.order.position == b.order.position)
            .map(|group| Self::row_at(group[0].order.position))
            .take_while(|&row| row < self.row_count())
    }

    pub fn loaded_rows(&self) -> Vec<Range<usize>> {
        if let Some(range) = self.coverage() {
            return (!range.is_empty()).then_some(range).into_iter().collect();
        }
        let mut runs: Vec<Range<usize>> = Vec::new();
        for row in self.occupied() {
            match runs.last_mut() {
                Some(run) if run.end == row => run.end += 1,
                Some(_) | None => runs.push(row..row + 1),
            }
        }
        runs
    }

    pub fn holds_every_event(&self) -> bool {
        if self.window().is_some() {
            return self.complete() && !self.missing() && !self.earlier() && !self.later();
        }
        self.row_count() > 0 && self.occupied().count() == self.row_count()
    }

    /// Rows past the last count as held.
    pub fn holds(&self, rows: Range<usize>) -> bool {
        let mut rows = rows.start..rows.end.min(self.row_count());
        if let Some(covered) = self.coverage() {
            return rows.is_empty() || (covered.start <= rows.start && rows.end <= covered.end);
        }
        rows.all(|row| self.covers(row))
    }

    /// Places covered by the window but drawn elsewhere or omitted by its filter.
    pub fn empty_rows(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        let covered = self.coverage().filter(|rows| !rows.is_empty()).unwrap_or_default();
        let mut next = covered.start;
        let end = covered.end;
        let rows = self.occupied().filter(move |row| covered.contains(row));
        rows.chain([end]).filter_map(move |row| {
            let gap = next..row;
            next = row + 1;
            (!gap.is_empty()).then_some(gap)
        })
    }

    /// A covered place without an item has no visible row.
    pub fn covers(&self, row: usize) -> bool {
        self.coverage().map_or_else(|| self.item_at(row).is_some(), |range| range.contains(&row))
    }

    pub(super) fn coverage(&self) -> Option<Range<usize>> {
        self.window()?;
        if self.missing() {
            return Some(0..0);
        }
        let items = self.items();
        let count = self.row_count();
        let first = if self.earlier() || !self.complete() {
            items.first().map_or(count, |item| Self::row_at(item.order.position).min(count))
        } else {
            0
        };
        let end = if self.later() {
            items.last().map_or(0, |item| (Self::row_at(item.order.position) + 1).min(count))
        } else {
            count
        };
        Some(first..end)
    }

    pub(crate) fn progress(&mut self, through: Seq) -> bool {
        if through <= self.through {
            return false;
        }
        self.through = through;
        self.retire_pending();
        true
    }

    /// The previous rows can stay on screen until the new reader sends its first saved batch.
    pub(crate) fn opening(&mut self, writing: Option<Writing>, through: Seq) {
        self.fill = Fill::Loading;
        self.writing(writing, through);
    }

    fn writing(&mut self, writing: Option<Writing>, through: Seq) {
        self.through = through;
        let tail = writing.map_or_default(|writing| writing.tail);
        if self.tail() != &tail {
            self.apply_tail(tail);
        }
    }

    fn extent(&mut self, last: Place, earlier: bool, later: bool) {
        let last = Position::of_place(last);
        if last != self.last && self.has_prompts_waiting() {
            self.outline.rows_moved();
        }
        self.last = last;
        self.earlier = earlier;
        self.later = later;
    }

    pub(crate) fn deliver(&mut self, document: &Document, delta: Delta) -> Result<bool> {
        let Delta { window, through, change, last, earlier, later, .. } = delta;
        let limit = match window {
            Window::Latest { count, .. } => count,
            Window::At { before, after, .. } | Window::Around { before, after, .. } => before + after + 1,
        };
        let missing = matches!(change, Change::Missing);
        let (items, writing, complete) = match change {
            Change::Writing(writing) => {
                self.writing(writing, through);
                return Ok(true);
            }
            Change::Covered => {
                self.extent(last, earlier, later);
                self.progress(through);
                return Ok(true);
            }
            Change::Missing => (Vec::new(), None, true),
            Change::Replace { newest, writing, complete } => {
                (newest.into_iter().map(Arc::new).collect(), writing, complete)
            }
            Change::Patch { order, changed, writing, complete } => (self.patch(order, changed)?, writing, complete),
        };
        let mut ids = HashSet::new();
        if items.len() > limit as usize
            || !items.is_sorted_by_key(|item| item.order)
            || items.iter().any(|item| item.order.position < Place::FIRST || !ids.insert(item.order.id))
        {
            return Err(Error::Malformed);
        }
        self.extent(last, earlier, later);
        self.window = Some(window);
        self.fill = if missing {
            Fill::Missing
        } else if complete {
            Fill::Complete
        } else {
            Fill::Loading
        };
        self.writing(writing, through);
        self.install(document, items);
        self.retire_pending();
        Ok(true)
    }

    fn install(&mut self, document: &Document, items: Vec<Arc<Item>>) {
        let provisional = document.child.is_none() && !self.outline_ready();
        for item in &items {
            if unchanged(self.items(), item) {
                continue;
            }
            let row = Self::row_at(item.order.position);
            self.touched(row..row + 1);
            self.recorded(item);
            if matches!(item.body, Body::ApprovalRequested { .. }) {
                self.apart.keep_if_waiting(item);
            }
            if provisional {
                self.outline.saw(item);
            }
            if matches!(item.body, Body::UserPrompt { .. }) {
                self.outline.rows_moved();
            }
        }
        let before = std::mem::replace(&mut self.items, Arc::new(Items::new(items)));
        let covered = self.coverage().unwrap_or_default();
        for item in &before.ordered {
            if unchanged(self.items(), item) {
                continue;
            }
            let row = Self::row_at(item.order.position);
            if covered.contains(&row) {
                self.touched(row..row + 1);
            }
            if matches!(item.body, Body::UserPrompt { .. }) {
                self.outline.rows_moved();
            }
        }
        self.changes.rows.get_or_insert(0..0);
    }

    fn patch(&self, order: Vec<Order>, changed: Vec<Item>) -> Result<Vec<Arc<Item>>> {
        let mut changed: HashMap<_, _> = changed.into_iter().map(|item| (item.order.id, Arc::new(item))).collect();
        order
            .into_iter()
            .map(|order| {
                let mut item = changed
                    .remove(&order.id)
                    .or_else(|| self.items.index(order.id).map(|index| self.items()[index].clone()))
                    .ok_or(Error::Malformed)?;
                if item.order != order {
                    Arc::make_mut(&mut item).order = order;
                }
                Ok(item)
            })
            .collect()
    }
}

fn unchanged(items: &[Arc<Item>], item: &Arc<Item>) -> bool {
    items.binary_search_by_key(&item.order, |i| i.order).is_ok_and(|index| Arc::ptr_eq(&items[index], item))
}
