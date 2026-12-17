use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;

use pages::before_live;
use position::Position;
use prompts::Settled;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{ClientMessageId, Place, QueuedPrompt, Seq, SettledAt};
use protocol::prompt::PromptFrom;
use protocol::tail::{StreamDelta, Tail};

use super::{approvals, outline, pages, position, prompts};

/// A target, not a cap: the viewport and live tail stay loaded even when they need more, since many events have no
/// height.
pub const MAX_LOADED_EVENTS: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row<'a> {
    Event(&'a SessionEvent),
    Unloaded,
}

/// Gathered into one however many updates it took, so a view that's slow to look sees the latest state rather than a
/// backlog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The rows that changed, as one range. The streaming tail is the row after the log's last row.
    pub rows: Option<Range<usize>>,
    /// Anything taken from the worktree may be out of date after a turn ends.
    pub turns_ended: usize,
    /// What waits is to be asked again, though no row changed.
    pub requests_fetched: bool,
}

/// A copy shares each event, the outline's lines, where each prompt was settled and the tail with the log it was
/// copied from, so it costs little however long the chat is.
#[derive(Clone, Debug, Default)]
pub struct SessionLog {
    pub(super) last: Position,
    /// The subscription delivers every page after this, so those aren't fetched.
    pub(super) received: Position,
    pub(super) events: BTreeMap<Position, Arc<SessionEvent>>,
    pub(super) positions: HashMap<Seq, Position>,
    pub(super) last_prompt_or_switch: Seq,
    pub(super) pages: BTreeSet<usize>,
    /// To be fetched again, and drawn until then.
    pub(super) stale: BTreeSet<usize>,
    pub(super) in_flight: BTreeSet<usize>,
    pub(super) failed: BTreeSet<usize>,
    /// The whole range the viewport needs, including its buffer.
    pub(super) focus: Range<usize>,
    /// The lowest row this frame couldn't draw.
    pub(super) unfetched: Option<usize>,
    /// Each under the ID it'll be recorded under.
    pub(super) pending: Vec<QueuedPrompt>,
    pub(super) tail: Arc<Tail>,
    pub(super) changes: Changes,
    pub(super) events_added: u64,
    pub(super) outline: outline::Outline,
    pub(super) settled: Settled,
    pub(super) apart: approvals::Apart,
}

impl SessionLog {
    pub fn new(last: Place) -> Self {
        let last = Position::of_place(last);
        let focus = last.row().unwrap_or(0);
        Self { last, received: before_live(last), focus: focus..focus + 1, ..Default::default() }
    }

    pub fn row_count(&self) -> usize {
        self.last.row().map_or(0, |last| last + 1)
    }

    /// The position of the newest event, or 0 when it has none.
    pub fn last(&self) -> Position {
        self.last
    }

    pub fn row(&self, index: usize) -> Row<'_> {
        match self.events.get(&Position::of_row(index)) {
            Some(event) => Row::Event(event.as_ref()),
            None => Row::Unloaded,
        }
    }

    pub fn row_of(&self, seq: Seq) -> Option<usize> {
        self.position_of(seq)?.row()
    }

    pub(super) fn position_of(&self, seq: Seq) -> Option<Position> {
        self.positions.get(&seq).copied()
    }

    /// A position only ever has the one event, so one put in again replaces itself.
    pub(super) fn insert(&mut self, event: SessionEvent) {
        let position = Position::of(&event);
        if matches!(event.body, EventBody::UserPrompt { .. } | EventBody::AgentChanged { .. }) {
            self.last_prompt_or_switch = self.last_prompt_or_switch.max(event.seq);
        }
        self.positions.insert(event.seq, position);
        self.events.insert(position, Arc::new(event));
    }

    pub fn pending_switch(&self, seq: Seq) -> bool {
        seq == self.last_prompt_or_switch && self.row_of(seq).is_some_and(|row| self.holds(row..self.row_count()))
    }

    pub fn answered_by(&self, seq: Seq) -> Option<protocol::model::AgentKind> {
        self.event_of(seq)?.answered_by
    }

    pub fn tail(&self) -> &Tail {
        &self.tail
    }

    /// The prompts sent and not yet recorded, in the order they were sent, which the tail draws after
    /// [`SessionLog::waiting_prompts`].
    pub fn pending(&self) -> &[QueuedPrompt] {
        &self.pending
    }

    pub(crate) fn received(&self) -> Position {
        self.received
    }

    pub fn apply_event(&mut self, event: SessionEvent) {
        let position = Position::of(&event);
        // One at 0 has no row, and no hub sends one, since it places every event from 1.
        let Some(row) = position.row() else { return };
        if let EventBody::UserPrompt { client_msg_id: Some(id), .. }
        | EventBody::CompactionAsked { client_msg_id: Some(id), .. } = &event.body
        {
            self.pending.retain(|prompt| prompt.client_msg_id != *id);
        }
        if let EventBody::UserPrompt { from: PromptFrom::QuestionReply { asked, reply, .. }, .. } = &event.body
            && let Some(position) = self.position_of(*asked)
            && let Some(index) = position.row()
            && let Some(original) = self.events.get_mut(&position)
            && let EventBody::QuestionAsked { reply: sent, .. } = &mut Arc::make_mut(original).body
        {
            *sent = Some(Box::new(protocol::model::SentQuestionReply { prompt: event.seq, reply: *reply.clone() }));
            self.touched(index..index + 1);
        }
        // Page reads already carry the outcome. A live decision also changes the row under the original reply.
        if let EventBody::GoalResolved { blocked, resolution } = &event.body
            && let Some(position) = self.position_of(*blocked)
            && let Some(index) = position.row()
            && let Some(original) = self.events.get_mut(&position)
            && let EventBody::GoalBlocked { resolution: outcome, .. } = &mut Arc::make_mut(original).body
        {
            *outcome = Some(*resolution);
            self.touched(index..index + 1);
        }
        if matches!(event.body, EventBody::UserPrompt { .. } | EventBody::AgentChanged { .. })
            && let Some(previous) = self.row_of(self.last_prompt_or_switch)
            && matches!(self.row(previous), Row::Event(e) if matches!(e.body, EventBody::AgentChanged { .. }))
        {
            self.touched(previous..previous + 1);
        }
        let waited = self.at_the_end();
        Arc::make_mut(&mut self.tail).on_event(event.seq, event.run, &event.body);
        self.outline.saw(&event);
        self.received = self.received.max(position);
        self.last = self.last.max(position);
        if matches!(event.body, EventBody::TurnEnded { .. }) {
            self.changes.turns_ended += 1;
        }
        // Its own row, and everything after it, up to the tail.
        self.touched(row..self.row_count() + 1);
        if let Some((prompt, at)) = SettledAt::of(&event) {
            self.settle(prompt, at);
        }
        self.moved_from_the_end(&waited);
        self.keep_live(position, event);
    }

    pub(crate) fn apply_tail(&mut self, tail: Tail) {
        self.tail = Arc::new(tail);
        self.touched(self.row_count()..self.row_count() + 1);
    }

    pub(crate) fn apply_delta(&mut self, delta: &StreamDelta) {
        Arc::make_mut(&mut self.tail).apply(delta);
        self.touched(self.row_count()..self.row_count() + 1);
    }

    /// Shows in the tail straight away. Recording it removes it.
    pub(crate) fn add_pending(&mut self, prompt: QueuedPrompt) {
        self.pending.push(prompt);
        self.touched(self.row_count()..self.row_count() + 1);
    }

    pub(crate) fn take_changes(&mut self) -> Changes {
        std::mem::take(&mut self.changes)
    }

    pub(super) fn touched(&mut self, rows: Range<usize>) {
        self.changes.rows = Some(match self.changes.rows.take() {
            Some(seen) => seen.start.min(rows.start)..seen.end.max(rows.end),
            None => rows,
        });
    }

    pub(crate) fn remove_pending(&mut self, client_msg_id: &ClientMessageId) -> Option<QueuedPrompt> {
        let at = self.pending.iter().position(|prompt| prompt.client_msg_id == *client_msg_id)?;
        let removed = self.pending.remove(at);
        self.touched(self.row_count()..self.row_count() + 1);
        Some(removed)
    }

    pub fn loaded_rows(&self) -> Vec<Range<usize>> {
        let mut runs: Vec<Range<usize>> = Vec::new();
        let recorded = self.row_count();
        let events = self.events.keys().filter_map(|position| position.row()).filter(|row| *row < recorded);
        for row in events {
            match runs.last_mut() {
                Some(run) if run.end == row => run.end += 1,
                Some(_) | None => runs.push(row..row + 1),
            }
        }
        runs
    }

    pub fn loaded_events(&self) -> usize {
        self.events.len()
    }

    /// Oldest first.
    pub fn loaded(&self) -> impl Iterator<Item = &SessionEvent> {
        self.events.values().map(Arc::as_ref)
    }

    /// Loaded events from the given row onward, oldest first.
    pub fn loaded_from(&self, row: usize) -> impl Iterator<Item = &SessionEvent> {
        self.events.range(Position::of_row(row)..).map(|(_, event)| event.as_ref())
    }

    /// A log that doesn't know yet how far its events go, as it doesn't until the hub says, holds none.
    pub fn holds_every_event(&self) -> bool {
        self.row_count() > 0 && self.events.len() == self.row_count()
    }

    /// Rows past the last count as held.
    pub fn holds(&self, rows: Range<usize>) -> bool {
        let rows = rows.start..rows.end.min(self.row_count());
        rows.is_empty() || self.events.range(Position::of_rows(rows.clone())).count() == rows.len()
    }

    /// Changes whenever looking through the events again could find something new, so a view can keep what it found
    /// until then.
    pub fn events_added(&self) -> u64 {
        self.events_added
    }
}
