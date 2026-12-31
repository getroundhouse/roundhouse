//! Which calls are in a row to the same tool. How each item stands to the calls around it is kept beside it, so a
//! window's groups can be read without any item's body, however far past the window they go.

use std::ops::RangeInclusive;

use protocol::client::reader::{Document, ItemId, Order};
use protocol::client::window::{CallGroup, Filter};
use protocol::model::{ChatId, Seq, SubagentId};
use rusqlite::{Connection, Row, params};
use transcript::calls::repeated::{Groups, InGroup, in_group};

use super::batch::{Batch, STORED_LIMIT};
use super::index::{Entry, ReaderError, View};
use super::window::changed_by;
use crate::store::{ByColumn, Columns, OneValue, StoreError, columns, place_column, place_of, seq_of};

// `in_group` is null for an item the chat draws no line for, empty for one that ends a group, and otherwise the tool.
columns! { struct Kept { position, seq, member, in_group } }

const IN_ORDER: &str =
    "transcript_items INDEXED BY conversation_order WHERE context_only=0 AND doc=? AND in_group IS NOT NULL";

/// Once the event's links are recorded, since it can change an item from before it, such as a call that failed.
pub(in crate::store) fn note(db: &Connection, chat: &ChatId, seq: Seq) -> Result<(), StoreError> {
    let changed = changed_by(db, chat, seq..=seq, u32::MAX)?.unwrap_or_default();
    let changed = changed.iter().map(|id| (id.seq.get(), Some(id.member)));
    let items: Vec<_> = std::iter::once((seq.get(), None)).chain(changed).collect();
    let items = serde_json::to_string(&items)?;
    let mut select = db.prepare_cached(
        "SELECT DISTINCT e.subagent FROM json_each(?2) k CROSS JOIN events e
         WHERE e.session_id=?1 AND e.seq=k.value->>0",
    )?;
    let children = select
        .query_map(params![chat.as_str(), items], OneValue::read::<Option<String>>)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for child in children {
        let document = Document { chat: chat.clone(), child: child.map(SubagentId::from) };
        let view = open(db, &document)?;
        view.keep(&view.entries(
            "json_each(?2) k CROSS JOIN transcript_items WHERE context_only=0 AND doc=?1 AND seq=k.value->>0
             AND member=coalesce(k.value->>1, member)",
            params![view.doc, items],
        )?)?;
    }
    Ok(())
}

/// How many items are noted before `note_all` says how far it's got.
const NOTED_AT_ONCE: usize = 1000;

/// Everything recorded so far, in one chat or in all of them. Tells `at` how many items it has noted, of how many.
pub(in crate::store) fn note_all(
    db: &Connection,
    chat: Option<&ChatId>,
    mut at: impl FnMut(u64, u64),
) -> Result<(), StoreError> {
    columns! { struct Of { session_id, child } }
    let mut select =
        db.prepare(&format!("SELECT {} FROM transcript_documents WHERE ?1 IS NULL OR session_id=?1", Of::LIST))?;
    let c = Of::at(0);
    let documents = select
        .query_map([chat.map(ChatId::as_str)], |row| {
            let child = row.at::<Option<String>>(c.child)?.map(SubagentId::from);
            Ok(Document { chat: row.at::<String>(c.session_id)?.into(), child })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // Every chat's, even for one chat, whose caller doesn't ask how far it's got.
    let of = db.query_row("SELECT count(*) FROM transcript_items WHERE context_only=0", [], OneValue::read)?;
    let mut done = 0;
    for document in documents {
        let view = open(db, &document)?;
        for entries in
            view.entries("transcript_items WHERE context_only=0 AND doc=?", [view.doc])?.chunks(NOTED_AT_ONCE)
        {
            view.keep(entries)?;
            done += entries.len() as u64;
            at(done, of);
        }
    }
    Ok(())
}

fn open<'a>(db: &'a Connection, document: &'a Document) -> Result<View<'a>, StoreError> {
    View::open(db, document, Filter::Conversation).map_err(|error| match error {
        ReaderError::Database(error) => error.into(),
        ReaderError::Encoding(error) => error.into(),
        ReaderError::Missing
        | ReaderError::Changed
        | ReaderError::Invalid
        | ReaderError::Limit
        | ReaderError::Incomplete => StoreError::NotFound { kind: "chat", id: document.chat.to_string() },
    })
}

impl View<'_> {
    fn keep(&self, entries: &[Entry]) -> Result<(), StoreError> {
        let mut update =
            self.db.prepare_cached("UPDATE transcript_items SET in_group=? WHERE doc=? AND seq=? AND member=?")?;
        for &entry in entries {
            let ItemId { seq, member } = entry.order.id;
            update.execute(params![self.standing(entry)?, self.doc, seq.get(), member])?;
        }
        Ok(())
    }

    /// As the item a client gets would have it.
    fn standing(&self, entry: Entry) -> Result<Option<String>, StoreError> {
        let mut batch = Batch::default();
        let item = batch.load(self, &mut vec![entry], STORED_LIMIT).and_then(|()| batch.assemble(entry, false));
        Ok(match item {
            Ok(item) => match in_group(&item) {
                InGroup::Passes => None,
                InGroup::Ends => Some(String::new()),
                InGroup::Joins(tool) => Some(serde_json::to_string(&(tool.kind, tool.server, tool.name))?),
            },
            Err(ReaderError::Database(error)) => return Err(error.into()),
            // It reaches no client, so it can go in no group.
            Err(_) => Some(String::new()),
        })
    }

    pub(super) fn groups(&self, window: RangeInclusive<Order>) -> Result<Vec<CallGroup>, ReaderError> {
        let from = self.start_of_group(*window.start())?;
        let mut groups = Groups::within(window);
        let mut select = self.db.prepare_cached(&format!(
            "SELECT {} FROM {IN_ORDER} AND (position,seq,member)>=(?,?,?) ORDER BY position,seq,member",
            Kept::LIST
        ))?;
        let mut rows = select.query(at(self.doc, from))?;
        while let Some(row) = rows.next()? {
            let (order, tool) = kept(row)?;
            if groups.push(order, if tool.is_empty() { InGroup::Ends } else { InGroup::Joins(tool) }).is_break() {
                break;
            }
        }
        Ok(groups.finish())
    }

    /// The first call of the group that goes on into the window, or where the window starts.
    fn start_of_group(&self, window: Order) -> Result<Order, ReaderError> {
        let mut next = self.db.prepare_cached(&format!(
            "SELECT {} FROM {IN_ORDER} AND (position,seq,member)>=(?,?,?) ORDER BY position,seq,member LIMIT 1",
            Kept::LIST
        ))?;
        let mut start = window;
        let mut rows = next.query(at(self.doc, window))?;
        let Some(tool) = rows.next()?.map(kept).transpose()?.map(|(_, tool)| tool).filter(|tool| !tool.is_empty())
        else {
            return Ok(start);
        };
        let mut before = self.db.prepare_cached(&format!(
            "SELECT {} FROM {IN_ORDER} AND (position,seq,member)<(?,?,?)
             ORDER BY position DESC,seq DESC,member DESC",
            Kept::LIST
        ))?;
        let mut rows = before.query(at(self.doc, window))?;
        while let Some(row) = rows.next()? {
            let (order, earlier) = kept(row)?;
            if earlier != tool {
                break;
            }
            start = order;
        }
        Ok(start)
    }
}

fn at(doc: Option<i64>, Order { position, id }: Order) -> impl rusqlite::Params {
    (doc, place_column(position), id.seq.get(), id.member)
}

fn kept(row: &Row<'_>) -> rusqlite::Result<(Order, String)> {
    let c = Kept::at(0);
    let id = ItemId { seq: seq_of(row, c.seq)?, member: row.at(c.member)? };
    Ok((Order { position: place_of(row, c.position)?, id }, row.at(c.in_group)?))
}
