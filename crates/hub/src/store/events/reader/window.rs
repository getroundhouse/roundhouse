use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use hub_scheduling::InMemory;
use protocol::client::reader::{Document, Item, ItemId, Order};
use protocol::client::window::{CallGroup, Waiting, Window};
use protocol::model::{ChatId, Place, Seq};
use rusqlite::{Connection, params};

use super::super::links;
use super::batch::{Batch, STORED_LIMIT};
use super::index::{Entry, ReaderError, View};
use crate::store::{ByColumn, Columns, OneValue, Store, columns};

// Leave room for live saves between deliveries.
const BATCH: usize = 32;
const WIRE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug)]
#[expect(clippy::struct_excessive_bools, reason = "Each edge, completion and replacement can change independently")]
pub(crate) struct Loaded {
    pub through: Seq,
    pub last: Place,
    pub items: Vec<Item>,
    /// Find skips the calls drawn from a proposal's record.
    pub proposal_calls: BTreeSet<ItemId>,
    pub visible: Vec<Order>,
    pub earlier: bool,
    pub later: bool,
    pub reset: bool,
    pub complete: bool,
    pub groups: Vec<CallGroup>,
    pub waiting: Waiting,
}

impl Store {
    #[cfg(test)]
    pub(crate) fn subscription_batch(
        &self,
        document: &Document,
        window: Window,
        covered: Seq,
        sent: Option<&[Order]>,
    ) -> Result<Loaded, ReaderError> {
        self.read_window(document, window, covered, sent, &InMemory::default())
    }

    /// May read ahead of live publication. Pair writing with the returned sequence only.
    pub(crate) fn read_window(
        &self,
        document: &Document,
        window: Window,
        covered: Seq,
        sent: Option<&[Order]>,
        memory: &InMemory,
    ) -> Result<Loaded, ReaderError> {
        if !window.valid() {
            return Err(ReaderError::Invalid);
        }
        let mut conn = self.reader.lock();
        let tx = conn.transaction()?;
        let view = View::open(&tx, document, window.filter())?;
        let (center, before, after) = match window {
            Window::Latest { count, .. } => (None, count, 0),
            Window::Around { item, before, after, .. } => (Some(view.get(item)?), before, after),
            Window::At { position, before, after, .. } => (view.at(position)?, before, after),
        };
        let mut left = view.neighbors(center, false, before + 1)?;
        let mut right = if center.is_some() { view.neighbors(center, true, after + 1)? } else { vec![] };
        let mut page = view.empty();
        page.earlier = left.len() > before as usize;
        page.later = right.len() > after as usize;
        left.truncate(before as usize);
        right.truncate(after as usize);
        // Load outward from the requested item, keeping every partial delivery contiguous.
        let mut keys = Vec::from_iter(center);
        for i in 0..left.len().max(right.len()) {
            keys.extend(left.get(i));
            keys.extend(right.get(i));
        }
        let reuse = view.reusable(covered, sent)?;
        page.reset = reuse.is_none();
        page.waiting = view.waiting(memory)?;
        page.fill(&view, &keys, &reuse.unwrap_or_default())?;
        if let [first, .., last] | [first @ last] = page.visible.as_slice() {
            page.groups = view.groups(*first..=*last)?;
        }
        Ok(page)
    }
}

columns! {struct Affected {seq="s.seq",member="s.member",parent="p.seq",block="p.member"}}

/// The items from before an event that it says more of. A report changes both the start and the calls that display that
/// turn. `None` past `most` links.
pub(super) fn changed_by(
    db: &Connection,
    chat: &ChatId,
    events: RangeInclusive<Seq>,
    most: u32,
) -> rusqlite::Result<Option<BTreeSet<ItemId>>> {
    let sql = format!(
        "SELECT {} FROM transcript_sources s LEFT JOIN transcript_sources p
        ON p.session_id=s.session_id AND p.source_seq=s.seq AND p.source_member=s.member
        WHERE s.session_id=? AND s.source_seq>=? AND s.source_seq<=? LIMIT ?",
        Affected::LIST
    );
    let mut stmt = db.prepare_cached(&sql)?;
    let limit = i64::from(most) + 1;
    let mut rows = stmt.query(params![chat.as_str(), events.start().get(), events.end().get(), limit])?;
    let c = Affected::at(0);
    let mut changed = BTreeSet::new();
    let mut links = 0;
    while let Some(row) = rows.next()? {
        links += 1;
        if links > most {
            return Ok(None);
        }
        if let Some(seq) = row.at::<Option<u64>>(c.seq)? {
            changed.insert(ItemId { seq: Seq::new(seq), member: row.at(c.member)? });
        }
        if let Some(seq) = row.at::<Option<u64>>(c.parent)? {
            changed.insert(ItemId { seq: Seq::new(seq), member: row.at(c.block)? });
        }
    }
    Ok(Some(changed))
}

impl View<'_> {
    pub(super) fn empty(&self) -> Loaded {
        Loaded {
            through: self.through,
            last: self.last,
            visible: vec![],
            items: vec![],
            proposal_calls: BTreeSet::new(),
            earlier: false,
            later: false,
            reset: true,
            complete: true,
            groups: vec![],
            waiting: Waiting::default(),
        }
    }

    fn reusable(&self, covered: Seq, sent: Option<&[Order]>) -> Result<Option<BTreeSet<ItemId>>, ReaderError> {
        let Some(sent) = sent else { return Ok(None) };
        if covered > self.through {
            return Ok(None);
        }
        let mut previous: BTreeSet<_> = sent.iter().map(|k| k.id).collect();
        if covered < self.edited {
            self.refresh_prompts(sent, covered, &mut previous)?;
        }
        if self.linked <= covered {
            return Ok(Some(previous));
        }
        let Some(changed) = changed_by(self.db, &self.document.chat, covered.next()..=self.through, 512)? else {
            return Ok(None);
        };
        previous.retain(|id| !changed.contains(id));
        Ok(Some(previous))
    }

    // Only a settlement changes a prompt's delivery. A question says how its answer's went.
    fn refresh_prompts(
        &self,
        sent: &[Order],
        covered: Seq,
        previous: &mut BTreeSet<ItemId>,
    ) -> Result<(), ReaderError> {
        let sent: Vec<_> = sent.iter().filter(|k| k.id.member == 0).map(|k| k.id.seq).collect();
        let mut stmt = self.db.prepare_cached(
            "SELECT i.seq FROM json_each(?1) k CROSS JOIN transcript_items i
             WHERE i.doc=?2 AND i.seq=k.value AND i.member=0 AND (
                 i.settled>?3 OR
                 EXISTS (SELECT 1 FROM transcript_sources s JOIN transcript_items a
                    ON a.doc=i.doc AND a.seq=s.source_seq AND a.member=s.source_member
                    WHERE s.session_id=?4 AND s.seq=i.seq AND s.member=0 AND s.role=?5 AND a.settled>?3))",
        )?;
        let args = params![
            serde_json::to_string(&sent)?,
            self.doc,
            covered.get(),
            self.document.chat.as_str(),
            links::name(hub_transcript::Role::Answer)
        ];
        for seq in stmt.query_map(args, OneValue::read::<u64>)? {
            previous.remove(&ItemId { seq: Seq::new(seq?), member: 0 });
        }
        Ok(())
    }
}

impl Loaded {
    fn fill(&mut self, view: &View<'_>, keys: &[Entry], reuse: &BTreeSet<ItemId>) -> Result<(), ReaderError> {
        let mut bytes = WIRE_BYTES;
        let mut pending: Vec<_> = keys.iter().copied().filter(|k| !reuse.contains(&k.order.id)).take(BATCH).collect();
        let mut batch = Batch::default();
        batch.load(view, &mut pending, STORED_LIMIT)?;
        for key in keys {
            if !reuse.contains(&key.order.id) {
                if self.items.len() == pending.len() {
                    break;
                }
                let mut item = batch.assemble(*key, false)?;
                item.login = view.login_expiry(&item)?;
                let size = rrpc::encode(&item).map_err(|_| ReaderError::Incomplete)?.len();
                if size > bytes {
                    if self.items.is_empty() {
                        return Err(ReaderError::Limit);
                    }
                    break;
                }
                bytes -= size;
                self.items.push(item);
            }
            self.visible.push(key.order);
        }
        self.items.sort_by_key(|item| item.order);
        self.visible.sort_unstable();
        self.complete = self.visible.len() == keys.len();
        for key in &keys[self.visible.len()..] {
            if self.visible.first().is_some_and(|first| key.order < *first) {
                self.earlier = true;
            } else {
                self.later = true;
            }
        }
        Ok(())
    }
}
