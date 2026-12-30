//! A window or a page can split a row between any two members. Keep the selected occurrence
//! relative to its item so earlier members can load without moving it.

use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};

use client_core::transcript_log::Position;
use protocol::client::reader::{Hit, ItemId, Order, Passage};
use protocol::model::{RevisionNumber, Seq};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct At {
    pub order: Order,
    pub nth: usize,
}

impl At {
    pub(super) fn row(self) -> usize {
        Position::of_place(self.order.position).row().unwrap_or_default()
    }
}

#[derive(Default)]
pub(super) struct Counts {
    items: BTreeMap<Order, Matches>,
}

#[derive(Default)]
struct Matches {
    count: usize,
    title: Option<RevisionNumber>,
    /// Each output passage begins after the item's inline matches and all earlier passages.
    output: Vec<(usize, Passage)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub title: Option<RevisionNumber>,
    pub output: Option<Passage>,
    pub nth: usize,
}

impl Counts {
    pub(super) fn add_page(&mut self, hits: Vec<Hit>) {
        for hit in hits {
            let Ok(count) = usize::try_from(hit.count) else { continue };
            if count == 0 || Position::of_place(hit.order.position).row().is_none() {
                continue;
            }
            let item = self.items.entry(hit.order).or_default();
            if let Some(output) = hit.output {
                item.output.push((item.count, output));
            } else {
                item.title = hit.title;
            }
            item.count += count;
        }
    }

    #[cfg(test)]
    pub(super) fn set(&mut self, order: Order, count: usize) {
        self.set_local(order, count, None);
    }

    pub(super) fn set_local(&mut self, order: Order, count: usize, title: Option<RevisionNumber>) {
        if count == 0 {
            self.items.remove(&order);
        } else {
            self.items.insert(order, Matches { count, title, ..Matches::default() });
        }
    }

    pub(super) fn target(&self, at: At) -> Option<Target> {
        let item = self.items.get(&at.order)?;
        if at.nth >= item.count {
            return None;
        }
        let through = item.output.partition_point(|(first, _)| *first <= at.nth);
        if let Some(&(first, output)) = item.output[..through].last() {
            Some(Target { title: None, output: Some(output), nth: at.nth - first })
        } else {
            Some(Target { title: item.title, output: None, nth: at.nth })
        }
    }

    #[cfg(test)]
    pub(super) fn rows(&self) -> Vec<(usize, usize)> {
        let mut rows = BTreeMap::new();
        for (order, item) in &self.items {
            let row = Position::of_place(order.position).row().unwrap();
            *rows.entry(row).or_insert(0) += item.count;
        }
        rows.into_iter().collect()
    }

    pub(super) fn total(&self) -> usize {
        self.items.values().map(|item| item.count).sum()
    }

    /// Zero-based across all items.
    pub(super) fn place(&self, at: At) -> Option<usize> {
        let item = self.items.get(&at.order)?;
        (at.nth < item.count).then(|| self.items.range(..at.order).map(|(_, item)| item.count).sum::<usize>() + at.nth)
    }

    pub(super) fn next(&self, from: Option<At>) -> Option<At> {
        let Some(at) = from else { return self.first() };
        if self.items.get(&at.order).is_some_and(|item| at.nth + 1 < item.count) {
            return Some(At { nth: at.nth + 1, ..at });
        }
        self.items
            .range((Excluded(at.order), Unbounded))
            .next()
            .map(|(&order, _)| At { order, nth: 0 })
            .or_else(|| self.first())
    }

    pub(super) fn previous(&self, from: Option<At>) -> Option<At> {
        if let Some(at) = from {
            if at.nth > 0
                && let Some(item) = self.items.get(&at.order)
            {
                return Some(At { nth: at.nth.min(item.count) - 1, ..at });
            }
            if let Some((&order, item)) = self.items.range(..at.order).next_back() {
                return Some(At { order, nth: item.count - 1 });
            }
        }
        self.items.last_key_value().map(|(&order, item)| At { order, nth: item.count - 1 })
    }

    pub(super) fn step(&self, at: Option<At>, forward: bool) -> Option<At> {
        if forward { self.next(at) } else { self.previous(at) }
    }

    pub(super) fn first_from(&self, row: usize) -> Option<At> {
        let position = Position::of_row(row).place();
        let start = Order { position, id: ItemId { seq: Seq::default(), member: 0 } };
        self.items.range(start..).next().map(|(&order, _)| At { order, nth: 0 }).or_else(|| self.first())
    }

    fn relocated(&self, at: At) -> At {
        if self.items.contains_key(&at.order) {
            return at;
        }
        let order = self.items.keys().find(|order| order.id == at.order.id).copied().unwrap_or(at.order);
        At { order, ..at }
    }

    /// Keep the same occurrence, the item's last if it has fewer now, or the next item if it has none.
    pub(super) fn kept(&self, at: At) -> Option<At> {
        let at = self.relocated(at);
        match self.items.get(&at.order) {
            Some(item) => Some(At { nth: at.nth.min(item.count - 1), ..at }),
            None => self.next(Some(at)),
        }
    }

    fn first(&self) -> Option<At> {
        self.items.first_key_value().map(|(&order, _)| At { order, nth: 0 })
    }
}

/// Keep the first direction separate. With no previous match, Next starts at
/// the beginning and Previous starts at the end.
pub(super) struct Steps {
    from: Option<At>,
    forward: bool,
    more: isize,
    pub(super) refresh: bool,
}

impl Steps {
    pub(super) fn new(from: Option<At>, forward: bool) -> Self {
        Self { from, forward, more: 0, refresh: false }
    }

    pub(super) fn push(&mut self, forward: bool) {
        self.more += if forward { 1 } else { -1 };
    }

    pub(super) fn destination(&self, counts: &Counts) -> Option<At> {
        let from = self.from.map(|at| counts.relocated(at));
        let mut at = counts.step(from, self.forward)?;
        for _ in 0..self.more.unsigned_abs() {
            at = counts.step(Some(at), self.more > 0)?;
        }
        Some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(row: usize, nth: usize) -> At {
        let position = Position::of_row(row).place();
        let order = Order { position, id: ItemId { seq: Seq::new(position.get()), member: 0 } };
        At { order, nth }
    }

    fn counts() -> Counts {
        let mut counts = Counts::default();
        counts.set(at(3, 0).order, 2);
        counts.set(at(9, 0).order, 1);
        counts
    }

    #[test]
    fn matches_go_in_order_row_by_row_and_round_again() {
        let counts = counts();

        assert_eq!(counts.next(None), Some(at(3, 0)));
        assert_eq!(counts.next(Some(at(3, 0))), Some(at(3, 1)));
        assert_eq!(counts.next(Some(at(3, 1))), Some(at(9, 0)));
        assert_eq!(counts.next(Some(at(9, 0))), Some(at(3, 0)), "after the last comes the first");
        assert_eq!(counts.previous(Some(at(3, 0))), Some(at(9, 0)), "before the first comes the last");
        assert_eq!(counts.previous(Some(at(9, 0))), Some(at(3, 1)));
        assert_eq!(counts.previous(None), Some(at(9, 0)));
        assert_eq!(counts.total(), 3);
        assert_eq!(counts.place(at(9, 0)), Some(2));
        assert_eq!(counts.place(at(9, 1)), None, "the item has only one");
    }

    #[test]
    fn steps_follow_a_moved_item_or_continue_from_the_gap_it_left() {
        let mut counts = counts();
        let old = at(5, 0);
        let moved = At { order: Order { id: old.order.id, ..at(10, 0).order }, nth: 0 };
        let mut next = Steps::new(Some(old), true);
        let previous = Steps::new(Some(old), false);
        assert_eq!(next.destination(&counts), Some(at(9, 0)));
        assert_eq!(previous.destination(&counts), Some(at(3, 1)));

        counts.set(moved.order, 1);
        assert_eq!(next.destination(&counts), Some(at(3, 0)));
        assert_eq!(previous.destination(&counts), Some(at(9, 0)));
        next.push(true);
        next.push(false);
        next.push(false);
        assert_eq!(next.destination(&counts), Some(moved));
    }

    #[test]
    fn finding_starts_at_the_first_match_from_where_the_chat_is() {
        let counts = counts();

        assert_eq!(counts.first_from(4), Some(at(9, 0)));
        assert_eq!(counts.first_from(3), Some(at(3, 0)));
        assert_eq!(counts.first_from(10), Some(at(3, 0)), "with none below, the first of all");
        assert_eq!(Counts::default().first_from(0), None);
    }

    #[test]
    fn a_match_shown_stays_as_near_as_it_can_when_counts_change() {
        let mut counts = counts();

        counts.set(at(3, 0).order, 1);
        assert_eq!(counts.kept(at(3, 1)), Some(at(3, 0)), "the item's last, when it has fewer");
        counts.set(at(3, 0).order, 0);
        assert_eq!(counts.kept(at(3, 0)), Some(at(9, 0)), "the next on, when it has none");
        assert_eq!(counts.previous(Some(at(3, 0))), Some(at(9, 0)), "from a row with none, back round");
    }
}
