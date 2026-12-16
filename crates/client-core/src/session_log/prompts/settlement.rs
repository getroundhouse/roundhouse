use std::collections::BTreeMap;
use std::sync::Arc;

use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Seq, SettledAt, Settlement};

use super::super::{Row, SessionLog};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptState {
    Waiting,
    Taken,
    Dropped,
}

/// The agent reads a prompt sent mid-turn only once it can, so it's drawn after what the agent did before then,
/// rather than where the hub recorded it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptAt {
    Own,
    Settled(usize),
    End,
}

/// Where each prompt was last settled, by where it was recorded. A log of a stretch of the chat, read for finding, is
/// given a copy, so it puts each prompt where the chat does.
#[derive(Clone, Debug, Default)]
pub struct Settled(pub(super) Arc<BTreeMap<Seq, SettledAt>>);

impl Settled {
    pub(super) fn at(&self, prompt: Seq) -> Option<SettledAt> {
        self.0.get(&prompt).copied()
    }

    /// The last event to settle a prompt is where it's drawn, so an earlier one changes nothing. Returns whether
    /// anything changed.
    pub(super) fn settle(&mut self, prompt: Seq, at: SettledAt) -> bool {
        if self.0.get(&prompt).is_some_and(|known| known.seq >= at.seq) {
            return false;
        }
        Arc::make_mut(&mut self.0).insert(prompt, at);
        true
    }

    /// A compaction asked for is settled the same way and counts too, since the hub refuses one while a prompt is
    /// waiting.
    pub(super) fn newest(&self) -> Option<Seq> {
        self.0.keys().next_back().copied()
    }
}

impl SessionLog {
    /// One the agent dropped can still be taken by the agent after it, so the last event to settle it says. Until the
    /// hub's list has said, or where it says in a newer hub's way, that's found from what's loaded after the prompt.
    pub fn prompt_state(&self, seq: Seq) -> PromptState {
        match self.settled.at(seq).and_then(|at| at.how) {
            Some(Settlement::Taken) => return PromptState::Taken,
            Some(Settlement::Dropped) => return PromptState::Dropped,
            Some(Settlement::Unknown) | None => {}
        }
        let mut dropped = false;
        // This log holds every event about a prompt, since none is a subagent's. One past its end has nothing after
        // it yet.
        let Some(row) = self.row_of(seq) else { return PromptState::Waiting };
        for later in row + 1..self.row_count() {
            // Not loaded, so far behind the tail, where it was settled long ago.
            let Row::Event(event) = self.row(later) else {
                return if dropped { PromptState::Dropped } else { PromptState::Taken };
            };
            if matches!(event.body, EventBody::PromptTaken { prompt } if prompt == seq) {
                return PromptState::Taken;
            }
            dropped |= matches!(event.body, EventBody::PromptDropped { prompt } if prompt == seq);
        }
        if dropped { PromptState::Dropped } else { PromptState::Waiting }
    }

    /// Unsettled, it waits at the end while it's newer than every settled prompt. The agent takes prompts in the order
    /// it was sent them, so an older one was settled too, even where the log doesn't say.
    pub fn prompt_at(&self, seq: Seq) -> PromptAt {
        match self.settled.at(seq) {
            Some(at) => {
                // Until the event that settled it arrives, as when the hub's list says first, it stays at the end.
                let row = Self::row_at(at.place);
                if row < self.row_count() { PromptAt::Settled(row) } else { PromptAt::End }
            }
            None if self.settled.newest().is_some_and(|newest| seq > newest) => PromptAt::End,
            None => PromptAt::Own,
        }
    }

    /// A prompt at the end is in the tail's row, after the log's rows.
    pub fn row_drawing(&self, seq: Seq) -> Option<usize> {
        if !self.outline.is_prompt(seq) {
            return self.row_of(seq);
        }
        if let Some(place) = self.outline.question_place(seq) {
            return Some(Self::row_at(place));
        }
        match self.prompt_at(seq) {
            PromptAt::Own => self.row_of(seq),
            PromptAt::Settled(row) => Some(row),
            PromptAt::End => Some(self.row_count()),
        }
    }

    pub fn prompt_settled_in(&self, event: &SessionEvent) -> Option<&SessionEvent> {
        let (prompt, _) = SettledAt::of(event)?;
        let row = self.row_of(event.seq)?;
        if self.prompt_at(prompt) != PromptAt::Settled(row) {
            return None;
        }
        let prompt = self.event_of(prompt)?;
        // A compaction asked for is settled the same way, and its own row draws it.
        matches!(prompt.body, EventBody::UserPrompt { .. }).then_some(prompt)
    }

    /// Oldest first.
    pub fn waiting_prompts(&self) -> Vec<&SessionEvent> {
        let mut waiting: Vec<&SessionEvent> =
            self.at_the_end().into_iter().filter_map(|seq| self.event_of(seq)).collect();
        waiting.reverse();
        waiting
    }

    pub fn has_prompts_waiting(&self) -> bool {
        !self.pending.is_empty() || !self.at_the_end().is_empty()
    }

    pub fn settled_prompts(&self) -> Settled {
        self.settled.clone()
    }

    #[must_use]
    pub fn knowing(self, settled: Settled) -> Self {
        Self { settled, ..self }
    }

    /// Newest first.
    pub(in super::super) fn at_the_end(&self) -> Vec<Seq> {
        self.outline.newest_prompts().take_while(|seq| self.prompt_at(*seq) == PromptAt::End).collect()
    }

    pub(in super::super) fn event_of(&self, seq: Seq) -> Option<&SessionEvent> {
        self.events.get(&self.position_of(seq)?).map(Arc::as_ref)
    }

    pub(in super::super) fn settle(&mut self, prompt: Seq, at: SettledAt) {
        let left = self.settled.at(prompt);
        if self.settled.settle(prompt, at) {
            self.prompt_moved(prompt, left);
        }
    }

    /// `waited` is the prompts at the end before the event. One can leave the end without being settled anew, as when
    /// the event the hub's list said settled it arrives. The outline puts those at the end in the tail's row, which
    /// moves with every event.
    pub(in super::super) fn moved_from_the_end(&mut self, waited: &[Seq]) {
        let waiting = self.at_the_end();
        for prompt in waited.iter().filter(|prompt| !waiting.contains(prompt)) {
            self.prompt_moved(*prompt, None);
        }
        if !waited.is_empty() || !waiting.is_empty() {
            self.outline.rows_moved();
        }
    }

    /// `left` is where it was settled before. Only a live event moves one to or from the end, and that changes the tail
    /// anyway.
    pub(in super::super) fn prompt_moved(&mut self, seq: Seq, left: Option<SettledAt>) {
        let settled = [left, self.settled.at(seq)].into_iter().flatten().map(|at| Self::row_at(at.place));
        let question = self.outline.question_place(seq).map(Self::row_at);
        let rows: Vec<usize> = self.row_of(seq).into_iter().chain(settled).chain(question).collect();
        for row in rows {
            if matches!(self.row(row), Row::Event(_)) {
                self.touched(row..row + 1);
            }
        }
        self.outline.rows_moved();
    }
}
