//! What a row says mustn't depend on how much of its chat is loaded, so code that draws one is given a [`Row`] or the
//! chat's [`End`] and never the log. Don't add a way to reach other rows from these. When a row needs something its
//! items don't say, have the hub send it. `docs/principles/transcript.md` has the rest of what must stay true.

use std::sync::Arc;

use protocol::client::reader::Item;
use protocol::event::ContentBlock;
use protocol::model::{QueuedPrompt, Seq};
use protocol::tail::Tail;

use super::items::settled_by;
use super::{Position, TranscriptLog};

/// What the list draws at one place.
#[derive(Clone, Debug)]
pub enum Drawn<'a> {
    Row(Row<'a>),
    End(End<'a>),
}

/// The items at one place in the chat, with none where nothing is drawn. It can hold several prompts and part of a
/// message.
#[derive(Clone, Copy, Debug)]
pub struct Row<'a>(&'a [Arc<Item>]);

/// What follows the last row.
#[derive(Clone, Debug)]
pub struct End<'a> {
    pub tail: &'a Tail,
    /// Recorded and not yet taken, oldest first. An answer stays on its question.
    pub waiting: Vec<Recorded<'a>>,
    /// On their way to the hub, in the order they were sent.
    pub sending: &'a [QueuedPrompt],
}

/// One event's items. A message's can start partway through it.
#[derive(Clone, Copy, Debug)]
pub struct Recorded<'a> {
    first: &'a Item,
    items: &'a [Arc<Item>],
}

impl<'a> Drawn<'a> {
    pub fn events(&self) -> Vec<Recorded<'a>> {
        match self {
            Self::Row(row) => row.events().collect(),
            Self::End(end) => end.waiting.clone(),
        }
    }
}

impl<'a> Row<'a> {
    pub fn items(self) -> &'a [Arc<Item>] {
        self.0
    }

    pub fn first(self) -> Option<&'a Item> {
        self.0.first().map(Arc::as_ref)
    }

    pub fn events(self) -> impl Iterator<Item = Recorded<'a>> {
        events(self.0)
    }
}

impl<'a> Recorded<'a> {
    pub fn first(self) -> &'a Item {
        self.first
    }

    pub fn items(self) -> &'a [Arc<Item>] {
        self.items
    }

    pub fn blocks(self) -> impl Iterator<Item = (&'a Item, &'a ContentBlock)> {
        self.items.iter().filter_map(|item| Some((item.as_ref(), item.block()?)))
    }

    /// A prompt's texts are kept under the event that settled it.
    pub fn drawing_seq(self) -> Seq {
        settled_by(self.first).unwrap_or(self.first.order.id.seq)
    }
}

impl TranscriptLog {
    /// `None` until it's loaded.
    pub fn drawn(&self, ix: usize) -> Option<Drawn<'_>> {
        if ix >= self.row_count() {
            let end = End { tail: self.tail(), waiting: self.waiting_prompts(), sending: self.pending() };
            return Some(Drawn::End(end));
        }
        self.row(ix).map(Drawn::Row)
    }

    /// `None` until it's loaded.
    pub fn row(&self, ix: usize) -> Option<Row<'_>> {
        let items = self.items_at(ix);
        (!items.is_empty() || self.covers(ix)).then_some(Row(items))
    }

    /// The loaded rows to measure again when something besides the log changes what `changed` says of an item.
    pub fn rows_with(&self, changed: impl Fn(&Item) -> bool) -> Vec<usize> {
        let mut rows: Vec<usize> = self
            .items()
            .iter()
            .filter(|item| changed(item))
            .filter_map(|item| Position::of_place(item.order.position).row())
            .collect();
        rows.dedup();
        rows
    }

    /// The row whose message starts before what's loaded.
    pub fn starts_partway(&self) -> Option<usize> {
        let first = self.items().first().filter(|item| item.order.id.member > 0)?;
        Position::of_place(first.order.position).row()
    }

    /// Everything loaded, for Find alone. It counts what this device has while the hub is still counting, and the hub
    /// never counts a single letter. That changes what a search finds, not what a row says.
    pub fn items_for_find(&self) -> &[Arc<Item>] {
        self.items()
    }

    pub fn same_items(&self, other: &Self) -> bool {
        self.items() == other.items()
    }
}

pub(super) fn events(items: &[Arc<Item>]) -> impl Iterator<Item = Recorded<'_>> {
    items
        .chunk_by(|a, b| a.order.id.seq == b.order.id.seq)
        .filter_map(|items| Some(Recorded { first: items.first()?, items }))
}
