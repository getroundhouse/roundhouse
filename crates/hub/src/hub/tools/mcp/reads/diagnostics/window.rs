//! Select a window from an ordered stream after resolving its evidence. Keep at most a
//! page on each side of the anchor even for a long chat.

use std::collections::VecDeque;

use diagnostics::{Category, Entry};
use protocol::model::{RunId, Seq};

#[derive(Default)]
pub(super) struct Filter {
    pub(super) run: Option<RunId>,
    pub(super) categories: Vec<Category>,
    pub(super) kinds: Vec<String>,
    pub(super) since_ms: Option<i64>,
    pub(super) until_ms: Option<i64>,
}

impl Filter {
    fn matches(&self, entry: &Entry) -> bool {
        let fact = &entry.fact;
        self.run.is_none_or(|run| entry.run == Some(run))
            && self.since_ms.is_none_or(|start| start <= entry.at_ms)
            && self.until_ms.is_none_or(|end| entry.at_ms < end)
            && (self.categories.is_empty() || self.categories.contains(&fact.category()))
            && (self.kinds.is_empty() || self.kinds.iter().any(|kind| kind == fact.kind()))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Position {
    #[default]
    Latest,
    Before(Seq),
    After(Seq),
    Around(Seq),
}

pub(in crate::hub::tools::mcp::reads) struct Window {
    through: Seq,
    filter: Filter,
    position: Position,
    limit: usize,
    left: VecDeque<Entry>,
    right: VecDeque<Entry>,
    earlier: bool,
    later: bool,
}

impl Window {
    pub(in crate::hub::tools::mcp::reads) const DEFAULT: usize = 40;
    pub(in crate::hub::tools::mcp::reads) const MAX: usize = 100;

    pub(super) fn new(through: Seq, filter: Filter, position: Position, limit: usize) -> Option<Self> {
        if !(1..=Self::MAX).contains(&limit) {
            return None;
        }
        Some(Self {
            through,
            filter,
            position,
            limit,
            left: VecDeque::new(),
            right: VecDeque::new(),
            earlier: false,
            later: false,
        })
    }

    /// Return the sequence excluded or evicted so callers can discard its conversation text too.
    pub(super) fn push(&mut self, entry: Entry) -> Option<Seq> {
        if entry.seq > self.through || !self.filter.matches(&entry) {
            return Some(entry.seq);
        }
        let on_left = match self.position {
            Position::Latest => true,
            Position::Before(seq) => {
                if entry.seq >= seq {
                    self.later = true;
                    return Some(entry.seq);
                }
                true
            }
            Position::After(seq) => {
                if entry.seq <= seq {
                    self.earlier = true;
                    return Some(entry.seq);
                }
                false
            }
            Position::Around(seq) => entry.seq < seq,
        };
        if on_left {
            self.left.push_back(entry);
            if self.left.len() > self.limit {
                self.earlier = true;
                return self.left.pop_front().map(|old| old.seq);
            }
        } else if self.right.len() == self.limit {
            self.later = true;
            return Some(entry.seq);
        } else {
            self.right.push_back(entry);
        }
        None
    }

    /// A byte budget can cut the window further. Never jump past an event that
    /// didn't fit. The reader pages a single large message's blocks separately.
    pub(super) fn page(mut self, fits: impl Fn(&Page) -> bool) -> Page {
        let mut page = Page { through_seq: self.through, ..Page::default() };
        let mut take_left = false;
        while page.events.len() < self.limit && (!self.left.is_empty() || !self.right.is_empty()) {
            let left = self.right.is_empty() || (take_left && !self.left.is_empty());
            if left {
                if let Some(entry) = self.left.pop_back() {
                    page.events.push_front(entry);
                }
            } else if let Some(entry) = self.right.pop_front() {
                page.events.push_back(entry);
            }
            page.positions(self.earlier || !self.left.is_empty(), self.later || !self.right.is_empty());
            if page.events.len() > 1 && !fits(&page) {
                if left {
                    page.events.pop_front();
                    self.earlier = true;
                } else {
                    page.events.pop_back();
                    self.later = true;
                }
                page.positions(self.earlier || !self.left.is_empty(), self.later || !self.right.is_empty());
                break;
            }
            take_left = !left;
        }
        page
    }
}

#[derive(Default)]
pub(super) struct Page {
    pub(super) through_seq: Seq,
    pub(super) before: Option<Seq>,
    pub(super) after: Option<Seq>,
    pub(super) events: VecDeque<Entry>,
}

impl Page {
    fn positions(&mut self, earlier: bool, later: bool) {
        self.before = self.events.front().filter(|_| earlier).map(|row| row.seq);
        self.after = self.events.back().filter(|_| later).map(|row| row.seq);
    }
}

#[cfg(test)]
mod tests {
    use diagnostics::Fact;

    use super::*;

    fn read(position: Position, limit: usize) -> Page {
        let filter = Filter {
            since_ms: Some(2),
            until_ms: Some(1000),
            categories: vec![Category::Delivery],
            run: Some(RunId::new(1)),
            kinds: vec!["prompt_taken".into()],
        };
        let mut window = Window::new(Seq::new(995), filter, position, limit).unwrap();
        for n in 1..=1010 {
            let fact = if n % 2 == 0 {
                Fact::PromptTaken { prompt_seq: Seq::new(n - 1) }
            } else {
                Fact::PromptDropped { prompt_seq: Seq::FIRST }
            };
            window.push(Entry::new(Seq::new(n), Some(RunId::new(1)), i64::try_from(n).unwrap(), fact));
        }
        window.page(|page| page.events.len() <= 5)
    }

    fn seqs(page: &Page) -> Vec<u64> {
        page.events.iter().map(|entry| entry.seq.get()).collect()
    }

    #[test]
    fn the_anchor_survives_a_smaller_budget_and_its_neighbors_open_in_both_directions() {
        let page = read(Position::Around(Seq::new(90)), Window::DEFAULT);
        assert_eq!(seqs(&page), [86, 88, 90, 92, 94]);
        assert_eq!(seqs(&read(Position::Before(page.before.unwrap()), 2)), [82, 84]);
        assert_eq!(seqs(&read(Position::After(page.after.unwrap()), 2)), [96, 98]);
        assert_eq!(seqs(&read(Position::Around(Seq::new(90)), 1)), [90]);
    }

    #[test]
    fn every_matching_sequence_is_reachable_once_while_new_events_arrive() {
        let mut all = Vec::new();
        let mut position = Position::Latest;
        loop {
            let page = read(position, Window::MAX);
            assert_eq!(page.through_seq, Seq::new(995));
            all.extend(seqs(&page).into_iter().rev());
            let Some(before) = page.before else { break };
            position = Position::Before(before);
        }
        assert_eq!(all, (1..=497).rev().map(|i| i * 2).collect::<Vec<_>>());
        assert_eq!(read(Position::After(Seq::new(990)), 5).after, None);
    }

    #[test]
    fn record_time_is_half_open_and_the_run_is_never_inferred_from_the_surroundings() {
        let filter = Filter { run: Some(RunId::new(2)), since_ms: Some(1), until_ms: Some(2), ..Filter::default() };
        let mut row = Entry::new(Seq::FIRST, None, 1, Fact::OwnTurn {});
        assert!(!filter.matches(&row));
        row.run = filter.run;
        assert!(filter.matches(&row));
        row.at_ms = 2;
        assert!(!filter.matches(&row));
    }
}
