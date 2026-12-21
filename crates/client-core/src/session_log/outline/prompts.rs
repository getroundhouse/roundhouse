use std::collections::BTreeMap;
use std::sync::Arc;

use protocol::client::reader::{Body, Item};
use protocol::client::transcripts::OutlineChange;
use protocol::event::CompactionOutcome;
use protocol::model::{CompactionLine, Place, PromptFrom, PromptLine, Seq, SettledAt};

use super::super::{PromptState, SessionLog};

/// Keeps short lines when the corresponding items leave the window.
#[derive(Clone, Debug, Default)]
pub(in super::super) struct Outline {
    pub(in super::super) newest_settled: Option<Seq>,
    pub(super) lines: Arc<BTreeMap<Seq, PromptLine>>,
    pub(super) compactions: Arc<BTreeMap<Seq, CompactionLine>>,
    pub(super) changes: u64,
    /// A refresh keeps the last complete outline on screen.
    listed: bool,
}

impl Outline {
    pub(in super::super) fn emptied(&self) -> Self {
        Self { changes: self.changes + 1, ..Self::default() }
    }

    /// The outline watch can arrive after the first batches or be unavailable.
    pub(in super::super) fn saw(&mut self, item: &Item) {
        let seq = item.order.id.seq;
        if let Body::UserPrompt { prompt, from, .. } = &item.body {
            let files = u32::try_from(prompt.files.len()).unwrap_or(u32::MAX);
            let line = PromptLine::new(seq, &prompt.text, files).placed(item.place).written_by(from.clone());
            self.add(line);
        }
        if let Body::AgentCompacted {
            outcome: CompactionOutcome::Compacted { by, before_tokens, after_tokens, .. },
            ..
        } = &item.body
        {
            self.add_compaction(CompactionLine {
                seq,
                place: item.place,
                by: *by,
                before_tokens: *before_tokens,
                after_tokens: *after_tokens,
            });
        }
    }

    pub(in super::super) fn add(&mut self, mut line: PromptLine) {
        let seq = line.seq();
        if let Some(at) = self.settled(seq)
            && line.settled().is_none_or(|new| new.seq < at.seq)
        {
            line.settle(at);
        }
        if line.settled().is_some() {
            self.newest_settled = self.newest_settled.max(Some(seq));
        }
        if self.lines.get(&seq) != Some(&line) {
            Arc::make_mut(&mut self.lines).insert(seq, line);
            self.changes += 1;
        }
    }

    pub(in super::super) fn newest_prompt(&self) -> Option<Seq> {
        self.lines.keys().next_back().copied()
    }

    pub(in super::super) fn settled(&self, seq: Seq) -> Option<SettledAt> {
        self.lines.get(&seq)?.settled()
    }

    pub(in super::super) fn delivery_row(&self, seq: Seq, tail: usize) -> Option<usize> {
        let line = self.lines.get(&seq)?;
        if let Some(at) = line.settled() {
            return Some(SessionLog::row_at(at.place).min(tail));
        }
        self.newest_settled.is_some_and(|newest| seq > newest).then_some(tail)
    }

    pub(in super::super) fn settle(&mut self, prompt: Seq, at: SettledAt) {
        if self.settled(prompt).is_some_and(|known| known.seq >= at.seq) {
            return;
        }
        self.newest_settled = self.newest_settled.max(Some(prompt));
        if let Some(line) = Arc::make_mut(&mut self.lines).get_mut(&prompt) {
            line.settle(at);
        }
        self.changes += 1;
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

    pub(in super::super) fn add_compaction(&mut self, line: CompactionLine) {
        if self.compactions.get(&line.seq) != Some(&line) {
            Arc::make_mut(&mut self.compactions).insert(line.seq, line);
            self.changes += 1;
        }
    }
}

impl SessionLog {
    pub(crate) fn metadata(&mut self, changes: Vec<OutlineChange>) {
        for change in changes {
            match change {
                OutlineChange::Prompt { line, client_msg_id } => {
                    if let Some(id) = client_msg_id {
                        self.recorded_at(&id, line.seq());
                    }
                    self.outline.add(line);
                }
                OutlineChange::Settled { prompt, at } => self.outline.settle(prompt, at),
                OutlineChange::Compaction(line) => self.outline.add_compaction(line),
                OutlineChange::CompactionAsked { seq, client_msg_id } => self.recorded_at(&client_msg_id, seq),
                OutlineChange::TurnEnded { .. } => self.changes.turns_ended += 1,
            }
        }
    }

    pub(crate) fn replace_outline(&mut self, lines: Vec<PromptLine>, compactions: Vec<CompactionLine>) {
        self.outline = self.outline.emptied();
        self.list_outline(lines, compactions);
    }

    pub(crate) fn list_outline(&mut self, lines: Vec<PromptLine>, compactions: Vec<CompactionLine>) {
        for line in lines {
            self.outline.add(line);
        }
        for line in compactions {
            self.outline.add_compaction(line);
        }
        self.outline.listed = true;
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
        self.outline.listed || (self.window().is_none() && self.holds_every_event())
    }

    /// An agent can still take a prompt the previous agent dropped.
    pub fn prompt_can_move(&self, seq: Seq) -> bool {
        self.outline.is_prompt(seq)
            && self.outline.question_place(seq).is_none()
            && (self.row_drawing(seq) == Some(self.row_count()) || self.prompt_state(seq) != PromptState::Taken)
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
}
