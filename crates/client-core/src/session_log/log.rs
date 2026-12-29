use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use protocol::client::reader::{Body, Item};
use protocol::client::window::{CallGroup, Waiting, Window};
use protocol::model::{ClientMessageId, Place, QueuedPrompt, Seq};
use protocol::tail::Tail;

use super::items::Items;
use super::{Position, outline};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Fill {
    #[default]
    Loading,
    Complete,
    Missing,
}

/// Gathered into one however many updates it took, so a view that's slow to look sees the latest state rather than a
/// backlog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The rows that changed, as one range. The streaming tail is the row after the log's last row.
    pub rows: Option<Range<usize>>,
    /// Anything taken from the worktree may be out of date after a turn ends.
    pub turns_ended: usize,
    /// What waits for the person, which can change with no row loaded that says so.
    pub waiting: bool,
}

/// Only a chat that exhausted its automatic retries shows a warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatRetry {
    Available,
    Reconnecting,
}

/// Frames share the window and tail until either changes.
#[derive(Clone, Debug, Default)]
pub struct SessionLog {
    pub(crate) retry: Option<ChatRetry>,
    pub(super) items: Arc<Items>,
    pub(super) groups: Arc<[CallGroup]>,
    pub(super) window: Option<Window>,
    pub(super) fill: Fill,
    pub(super) earlier: bool,
    pub(super) later: bool,
    pub(super) through: Seq,
    pub(super) last: Position,
    /// Each under the ID it'll be recorded under.
    pub(super) pending: Vec<QueuedPrompt>,
    /// A send can be acknowledged before its item arrives, including just before a disconnect.
    pub(super) recorded: HashMap<ClientMessageId, Seq>,
    pub(super) tail: Arc<Tail>,
    pub(super) changes: Changes,
    pub(super) outline: outline::Outline,
    /// `None` until the hub says, and from one that doesn't.
    pub(super) waiting: Option<Arc<Waiting>>,
}

impl SessionLog {
    pub fn new(last: Place) -> Self {
        let last = Position::of_place(last);
        Self { last, ..Self::default() }
    }

    /// A hub places events from 1, so one at 0, which no hub lists, goes in the first row.
    pub(super) fn row_at(place: Place) -> usize {
        Position::of_place(place).row().unwrap_or(0)
    }

    pub fn retry(&self) -> Option<ChatRetry> {
        self.retry
    }

    /// A session record can reserve rows before any of their contents arrive.
    pub fn has_messages(&self) -> bool {
        !self.items().is_empty() || !self.pending.is_empty() || !self.tail.messages.is_empty()
    }

    pub fn row_count(&self) -> usize {
        self.last.row().map_or(0, |last| last + 1)
    }

    /// The position of the newest event, or 0 when it has none.
    pub fn last(&self) -> Position {
        self.last
    }

    pub fn tail(&self) -> &Tail {
        &self.tail
    }

    /// The prompts sent and not yet recorded, in the order they were sent.
    pub(crate) fn pending(&self) -> &[QueuedPrompt] {
        &self.pending
    }

    pub(crate) fn apply_tail(&mut self, tail: Tail) {
        self.tail = Arc::new(tail);
        self.touched(self.row_count()..self.row_count() + 1);
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn loading(&self) -> String {
        format!(
            "{} rows, {:?} loaded in {:?}, complete {}",
            self.row_count(),
            self.loaded_rows(),
            self.window(),
            self.complete()
        )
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
            Some(seen) if !seen.is_empty() => seen.start.min(rows.start)..seen.end.max(rows.end),
            Some(_) | None => rows,
        });
    }

    pub(crate) fn remove_pending(&mut self, client_msg_id: &ClientMessageId) -> Option<QueuedPrompt> {
        let at = self.pending.iter().position(|prompt| prompt.client_msg_id == *client_msg_id)?;
        self.recorded.remove(client_msg_id);
        let removed = self.pending.remove(at);
        self.touched(self.row_count()..self.row_count() + 1);
        Some(removed)
    }

    pub(crate) fn recorded_at(&mut self, id: &ClientMessageId, seq: Seq) {
        if self.pending.iter().any(|prompt| &prompt.client_msg_id == id) {
            self.recorded.insert(id.clone(), seq);
            self.retire_pending();
        }
    }

    pub(super) fn retire_pending(&mut self) {
        if !self.complete() || self.recorded.is_empty() {
            return;
        }
        let through = self.through();
        let before = self.pending.len();
        self.pending.retain(|p| self.recorded.get(&p.client_msg_id).is_none_or(|seq| *seq > through));
        self.recorded.retain(|_, seq| *seq > through);
        if self.pending.len() != before {
            self.touched(self.row_count()..self.row_count() + 1);
        }
    }

    pub(super) fn recorded(&mut self, item: &Item) {
        if let Body::UserPrompt { client_msg_id: Some(id), .. }
        | Body::CompactionAsked { client_msg_id: Some(id), .. } = &item.body
        {
            self.remove_pending(id);
        }
    }
}
