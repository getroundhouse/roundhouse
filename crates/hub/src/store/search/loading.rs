use protocol::model::SessionId;
use rusqlite::Connection;
use tokio::sync::watch;

use super::corpus::Corpus;
use super::messages::{Message, MessageColumns};
use crate::store::{ByColumn, Columns, columns};

/// Transcript search's own connection, and what it has read through it.
pub(in crate::store) struct Finder {
    pub(in crate::store) conn: Connection,
    pub(super) corpus: Corpus,
    /// How many times the corpus has been emptied. A reader that began before the latest can't add to it.
    pub(super) emptied: watch::Sender<u64>,
}

impl Finder {
    pub(in crate::store) fn new(conn: Connection) -> Self {
        Self { conn, corpus: Corpus::default(), emptied: watch::Sender::new(0) }
    }

    /// Deleting an event frees its index row for another message, so whoever deletes or rewrites one calls this once
    /// it's written.
    pub(in crate::store) fn forget(&mut self) {
        self.corpus.empty();
        self.emptied.send_modify(|emptied| *emptied += 1);
    }
}

pub(super) struct Loaded {
    pub id: i64,
    pub chat: SessionId,
    /// `None` for an index row that isn't a message this build reads.
    pub message: Option<Message>,
}

/// Enough at once that a cold search of every message spends little of its time starting queries.
pub(super) const BATCH: usize = 512;

columns! { struct Indexed { id = "m.id", chat = "m.chat" } }

/// At most [`BATCH`] index rows, in any order. One that's gone since the caller listed it is left out.
pub(super) fn messages(conn: &Connection, ids: &[i64]) -> rusqlite::Result<Vec<Loaded>> {
    let mut loaded = Vec::with_capacity(ids.len());
    each_message(conn, ids, |row| {
        loaded.push(row);
        Ok::<_, rusqlite::Error>(())
    })?;
    Ok(loaded)
}

/// Like [`messages`], reading each row only once `visit` has taken the last. An error from `visit` ends it.
pub(super) fn each_message<E: From<rusqlite::Error>>(
    conn: &Connection,
    ids: &[i64],
    mut visit: impl FnMut(Loaded) -> Result<(), E>,
) -> Result<(), E> {
    if ids.is_empty() {
        return Ok(());
    }
    // One statement for every size of batch, with the rest of its places empty.
    let sql = format!(
        "SELECT {}, {} FROM transcript_messages m JOIN events e ON e.session_id=m.chat AND e.seq=m.seq
         WHERE m.id IN ({})",
        MessageColumns::LIST,
        Indexed::LIST,
        vec!["?"; BATCH].join(",")
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let places = ids.iter().map(Some).chain(std::iter::repeat(None)).take(BATCH);
    let mut rows = stmt.query(rusqlite::params_from_iter(places))?;
    let c = Indexed::at(MessageColumns::COUNT);
    while let Some(row) = rows.next()? {
        let chat = SessionId::from(row.at::<String>(c.chat)?);
        visit(Loaded { id: row.at(c.id)?, chat, message: Message::read(row)? })?;
    }
    Ok(())
}
