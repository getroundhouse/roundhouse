use std::collections::BTreeMap;
use std::sync::Arc;

use protocol::event::SessionEvent;
use protocol::model::{CompactionLine, Place, PromptFrom, PromptLine, Seq};

use super::super::{Position, PromptAt, PromptState, SessionLog};

/// Stays when the events are dropped, since each line is small.
#[derive(Clone, Debug, Default)]
pub(in super::super) struct Outline {
    /// Each without where it was settled, which the log keeps apart, since it changes after the line is made.
    pub(super) lines: Arc<BTreeMap<Seq, PromptLine>>,
    pub(super) compactions: Arc<BTreeMap<Seq, CompactionLine>>,
    pub(super) changes: u64,
    /// A refresh keeps the last complete outline on screen.
    listed: bool,
    listing: Listing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Listing {
    #[default]
    Wanted,
    Failed,
    Done,
}

impl Outline {
    pub(in super::super) fn emptied(&self) -> Self {
        Self { changes: self.changes + 1, ..Self::default() }
    }

    pub(in super::super) fn saw(&mut self, event: &SessionEvent) {
        if let Some(line) = PromptLine::of(event) {
            self.add(line);
        }
        if let Some(line) = CompactionLine::of(event) {
            self.add_compaction(line);
        }
    }

    pub(super) fn add(&mut self, line: PromptLine) {
        let line = line.unsettled();
        if self.lines.get(&line.seq()) != Some(&line) {
            Arc::make_mut(&mut self.lines).insert(line.seq(), line);
            self.changes += 1;
        }
    }

    pub(in super::super) fn newest_prompts(&self) -> impl Iterator<Item = Seq> + '_ {
        self.lines.keys().rev().copied()
    }

    pub(in super::super) fn question_place(&self, seq: Seq) -> Option<Place> {
        let PromptFrom::QuestionReply { asked_at, .. } = self.lines.get(&seq)?.author() else { return None };
        Some(*asked_at)
    }

    pub(in super::super) fn is_prompt(&self, seq: Seq) -> bool {
        self.lines.contains_key(&seq)
    }

    pub(in super::super) fn rows_moved(&mut self) {
        self.changes += 1;
    }

    pub(super) fn add_compaction(&mut self, line: CompactionLine) {
        if self.compactions.get(&line.seq) != Some(&line) {
            Arc::make_mut(&mut self.compactions).insert(line.seq, line);
            self.changes += 1;
        }
    }

    pub(in super::super) fn retry_failed(&mut self) {
        if self.listing == Listing::Failed {
            self.listing = Listing::Wanted;
        }
    }

    /// Keeps each line until another replaces it.
    pub(in super::super) fn list_again(&mut self) {
        self.listing = Listing::Wanted;
    }
}

impl SessionLog {
    pub(crate) fn wants_outline(&self) -> bool {
        self.outline.listing == Listing::Wanted
    }

    pub(crate) fn list_outline(&mut self, lines: Vec<PromptLine>, compactions: Vec<CompactionLine>) {
        for line in lines {
            let (seq, settled) = (line.seq(), line.settled());
            self.outline.add(line);
            if let Some(at) = settled {
                self.settle(seq, at);
            }
        }
        for line in compactions {
            self.outline.add_compaction(line);
        }
        self.outline.listed = true;
        self.outline.listing = Listing::Done;
    }

    pub(crate) fn outline_failed(&mut self) {
        self.outline.listing = Listing::Failed;
    }

    /// Oldest first. A prompt still on its way isn't one, since it has no place in the log yet.
    pub fn prompt_lines(&self) -> impl ExactSizeIterator<Item = &PromptLine> {
        self.outline.lines.values()
    }

    /// Oldest first.
    pub fn compaction_lines(&self) -> impl ExactSizeIterator<Item = &CompactionLine> {
        self.outline.compactions.values()
    }

    /// Changes whenever the prompt or compaction lines, or the rows they're drawn in, change, so a view can keep its
    /// copy until then.
    pub fn outline_changes(&self) -> u64 {
        self.outline.changes
    }

    /// Enough to number the prompts.
    pub fn outline_ready(&self) -> bool {
        self.outline.listed || self.holds_every_event()
    }

    /// An agent can still take a prompt the previous agent dropped.
    pub fn prompt_can_move(&self, seq: Seq) -> bool {
        self.outline.is_prompt(seq)
            && self.outline.question_place(seq).is_none()
            && (self.prompt_at(seq) == PromptAt::End || self.prompt_state(seq) != PromptState::Taken)
    }

    /// Resolve the original event again when a settlement moves a selected line.
    pub fn outline_row(&self, seq: Seq) -> Option<usize> {
        if let Some(line) = self.outline.lines.get(&seq) {
            return Some(self.prompt_row(line));
        }
        self.outline.compactions.get(&seq).map(|line| self.compaction_row(line))
    }

    pub fn prompt_row(&self, line: &PromptLine) -> usize {
        self.row_drawing(line.seq()).unwrap_or_else(|| Self::row_at(line.place()))
    }

    pub fn compaction_row(&self, line: &CompactionLine) -> usize {
        Self::row_at(line.place)
    }

    /// A hub places events from 1, so one at 0, which no hub lists, goes in the first row.
    pub(in super::super) fn row_at(place: Place) -> usize {
        Position::of_place(place).row().unwrap_or(0)
    }
}
