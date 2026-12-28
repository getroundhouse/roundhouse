use protocol::client::reader::{Document, ItemId, Order};
use protocol::client::window::Filter;
use protocol::model::{Place, Seq, SubagentId};
use rusqlite::{Connection, OptionalExtension, Params, Row, params};

use crate::store::{ByColumn, Columns, columns, place_column, place_of, seq_of};

#[derive(Debug, thiserror::Error)]
pub(crate) enum ReaderError {
    #[error("No such document, item or field")]
    Missing,
    #[error("The requested version is unavailable")]
    Changed,
    #[error("The requested window or UTF-8 range is invalid")]
    Invalid,
    #[error("The read exceeds its budget")]
    Limit,
    #[error("Incomplete transcript data")]
    Incomplete,
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
    #[error(transparent)]
    Encoding(#[from] serde_json::Error),
}

pub(super) struct View<'a> {
    pub db: &'a Connection,
    pub document: &'a Document,
    pub through: Seq,
    pub last: Place,
    pub edited: Seq,
    pub linked: Seq,
    pub newest: Option<Seq>,
    pub doc: Option<i64>,
    filter: Filter,
}

#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub order: Order,
    pub settled: Option<(Seq, bool)>,
    position: i64,
}

columns! {struct Head {
    last_seq, doc, newest, edited,
    linked = "coalesce((SELECT max(source_seq) FROM transcript_sources WHERE session_id=?1),0)",
    last = "coalesce((SELECT max(place) FROM events WHERE session_id=?1 AND subagent IS ?2),0)",
}}
columns! {struct Key {position,seq,member,settled,taken}}

impl<'a> View<'a> {
    pub(super) fn open(db: &'a Connection, document: &'a Document, filter: Filter) -> Result<Self, ReaderError> {
        let c = Head::at(0);
        let sql = format!(
            "SELECT {} FROM chats LEFT JOIN transcript_documents
            ON session_id=id AND child IS ?2 WHERE id=?1",
            Head::LIST
        );
        let child = document.child.as_ref().map(SubagentId::as_str);
        db.prepare_cached(&sql)?
            .query_row(params![document.chat.as_str(), child], |row| {
                Ok(Self {
                    db,
                    document,
                    through: seq_of(row, c.last_seq)?,
                    linked: seq_of(row, c.linked)?,
                    last: place_of(row, c.last)?,
                    doc: row.at(c.doc)?,
                    filter,
                    newest: row.at::<Option<u64>>(c.newest)?.map(Seq::new),
                    edited: Seq::new(row.at::<Option<u64>>(c.edited)?.unwrap_or_default()),
                })
            })
            .optional()?
            .ok_or(ReaderError::Missing)
    }

    pub(super) fn check_child(&self) -> Result<(), ReaderError> {
        if self.doc.is_none()
            && let Some(child) = &self.document.child
            && !self
                .db
                .prepare_cached("SELECT 1 FROM subagents WHERE session_id=? AND id=?")?
                .exists(params![self.document.chat.as_str(), child.as_str()])?
        {
            return Err(ReaderError::Missing);
        }
        Ok(())
    }

    fn entry(&self, row: &Row<'_>) -> rusqlite::Result<Entry> {
        let c = Key::at(0);
        let id = ItemId { seq: seq_of(row, c.seq)?, member: row.at(c.member)? };
        let position = place_of(row, c.position)?.min(self.last.next());
        let settled = row.at::<Option<u64>>(c.settled)?.map(Seq::new).zip(row.at(c.taken)?);
        Ok(Entry { order: Order { id, position }, position: row.at(c.position)?, settled })
    }

    pub(super) fn get(&self, id: ItemId) -> Result<Entry, ReaderError> {
        if id.seq > self.through {
            return Err(ReaderError::Missing);
        }
        let sql = format!(
            "SELECT {} FROM transcript_items WHERE doc=? AND seq=? AND member=? AND (? OR context_only=0)",
            Key::LIST
        );
        self.db
            .prepare_cached(&sql)?
            .query_row(params![self.doc, id.seq.get(), id.member, self.filter == Filter::Diagnostics], |row| {
                self.entry(row)
            })
            .optional()?
            .ok_or(ReaderError::Missing)
    }

    pub(super) fn entries(&self, from: &str, params: impl Params) -> rusqlite::Result<Vec<Entry>> {
        let mut select = self.db.prepare_cached(&format!("SELECT DISTINCT {} FROM {from}", Key::LIST))?;
        select.query_map(params, |row| self.entry(row))?.collect()
    }

    fn ordered_items(&self) -> &'static str {
        match self.filter {
            Filter::Conversation => "transcript_items INDEXED BY conversation_order WHERE context_only=0 AND doc=?",
            Filter::Diagnostics => "transcript_items WHERE doc=?",
        }
    }

    pub(super) fn at(&self, position: Place) -> Result<Option<Entry>, ReaderError> {
        let sql = format!(
            "SELECT {} FROM {} AND position>=?
            ORDER BY position,seq,member LIMIT 1",
            Key::LIST,
            self.ordered_items()
        );
        let key = self
            .db
            .prepare_cached(&sql)?
            .query_row(params![self.doc, place_column(position)], |row| self.entry(row))
            .optional()?;
        if key.is_some_and(|k| k.order.position >= position) {
            return Ok(key);
        }
        Ok(self.neighbors(None, false, 1)?.pop())
    }

    // Waiting prompts share a sentinel in the index. Only their public position follows the tail.
    pub(super) fn neighbors(
        &self,
        center: Option<Entry>,
        forward: bool,
        count: u32,
    ) -> Result<Vec<Entry>, ReaderError> {
        let (position, seq, member) = center
            .map_or(if forward { (0, 0, 0) } else { (i64::MAX, i64::MAX.cast_unsigned(), u32::MAX) }, |key| {
                (key.position, key.order.id.seq.get(), key.order.id.member)
            });
        let (op, order) =
            if forward { (">", "position,seq,member") } else { ("<", "position DESC,seq DESC,member DESC") };
        let sql = format!(
            "SELECT {} FROM {} AND (position,seq,member){op}(?,?,?)
            ORDER BY {order} LIMIT ?",
            Key::LIST,
            self.ordered_items()
        );
        let mut statement = self.db.prepare_cached(&sql)?;
        let rows = statement.query_map(params![self.doc, position, seq, member, count], |row| self.entry(row))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
