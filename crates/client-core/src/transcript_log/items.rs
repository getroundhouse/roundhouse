use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use protocol::client::reader::{Body, Delivery, Item, ItemId, Order, Part};
use protocol::client::window::CallGroup;
use protocol::model::Seq;

use super::{Position, TranscriptLog};

/// The outline and text caches look up many sequences per frame. Build one index for all readers of this slice.
#[derive(Clone, Debug, Default)]
pub(super) struct Items {
    pub(super) ordered: Vec<Arc<Item>>,
    first: OnceLock<HashMap<Seq, usize>>,
}

impl Items {
    pub(super) fn new(ordered: Vec<Arc<Item>>) -> Self {
        Self { ordered, first: OnceLock::new() }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(super) fn edit(&mut self) -> &mut Vec<Arc<Item>> {
        self.first.take();
        &mut self.ordered
    }

    fn at(&self, seq: Seq) -> Option<&Arc<Item>> {
        let first = self.first.get_or_init(|| {
            let mut offsets = HashMap::with_capacity(self.ordered.len());
            for (index, item) in self.ordered.iter().enumerate() {
                offsets.entry(item.order.id.seq).or_insert(index);
            }
            // An actual settlement in the window takes precedence over the prompt's alias.
            for (index, item) in self.ordered.iter().enumerate() {
                if let Some(delivery) = settled_by(item) {
                    offsets.entry(delivery).or_insert(index);
                }
            }
            offsets
        });
        Some(&self.ordered[*first.get(&seq)?])
    }

    pub(super) fn first(&self, seq: Seq) -> Option<&Arc<Item>> {
        self.at(seq).filter(|item| item.order.id.seq == seq)
    }

    pub(super) fn index(&self, id: ItemId) -> Option<usize> {
        let position = self.at(id.seq)?.order.position;
        self.ordered.binary_search_by_key(&Order { position, id }, |item| item.order).ok()
    }
}

impl TranscriptLog {
    pub(crate) fn items(&self) -> &[Arc<Item>] {
        &self.items.ordered
    }

    /// As the hub sent them, since it has the calls that aren't loaded.
    pub fn groups(&self) -> &Arc<[CallGroup]> {
        &self.groups
    }

    pub fn item(&self, id: ItemId) -> Option<&Item> {
        Some(&self.items()[self.items.index(id)?])
    }

    /// The first held member can be in the middle of a message.
    pub fn item_of(&self, seq: Seq) -> Option<&Item> {
        self.items.first(seq).map(Arc::as_ref)
    }

    pub fn item_row(&self, id: ItemId) -> Option<usize> {
        Position::of_place(self.item(id)?.order.position).row()
    }

    /// A selection can refer to a prompt by the sequence that took or dropped it.
    pub fn row_of(&self, seq: Seq) -> Option<usize> {
        Position::of_place(self.items.at(seq)?.order.position).row()
    }

    /// Orders a row's texts among the others, so a prompt that moved goes by the event it moved to.
    pub fn drawing_seq(&self, seq: Seq) -> Seq {
        self.item_of(seq).and_then(settled_by).unwrap_or(seq)
    }

    #[cfg(test)]
    pub(crate) fn item_at(&self, row: usize) -> Option<&Item> {
        self.items_at(row).first().map(Arc::as_ref)
    }

    pub(super) fn items_at(&self, row: usize) -> &[Arc<Item>] {
        let position = Position::of_row(row).place();
        let items = self.items();
        let start = items.partition_point(|item| item.order.position < position);
        let end = items.partition_point(|item| item.order.position <= position);
        &items[start..end]
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn loaded_events(&self) -> usize {
        self.items().chunk_by(|a, b| a.order.id.seq == b.order.id.seq).count()
    }

    pub(crate) fn restore(&mut self, part: &Part, text: String) -> bool {
        let Some(index) = self.items.index(part.item) else { return false };
        let partials = &self.items()[index].partials;
        if !partials.iter().any(|p| p.field == part.field && p.version == part.version && p.bytes == text.len() as u64)
        {
            return false;
        }
        let items = Arc::make_mut(&mut self.items);
        let item = Arc::make_mut(&mut items.ordered[index]);
        if !item.restore(part.field, text) {
            return false;
        }
        let row = Self::row_at(item.order.position);
        self.touched(row..row + 1);
        true
    }
}

/// `None` for one still in its own place, as the hub leaves a prompt from before it recorded which were taken.
pub(super) fn settled_by(item: &Item) -> Option<Seq> {
    if item.order.position != item.place
        && let Body::UserPrompt { .. } = item.body
        && let Delivery::Taken(at) | Delivery::Dropped(at) = item.delivery
    {
        return Some(at);
    }
    None
}
