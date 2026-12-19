use parking_lot::{Mutex, MutexGuard};
use rusqlite::Connection;
use tokio::sync::watch;

use super::loading::{BATCH, Loaded, messages};
use crate::store::{OneValue, Store, StoreError, lock};

impl Store {
    /// Changes each time a deletion empties what searches had read.
    pub(crate) fn search_emptied(&self) -> watch::Receiver<u64> {
        lock(&self.finder).emptied.subscribe()
    }

    /// How many of the index's rows nothing has read. No answer says, since a search reads what it's missing.
    #[cfg(test)]
    pub(crate) fn search_unread(&self) -> usize {
        let finder = lock(&self.finder);
        let mut rows = finder.conn.prepare("SELECT id FROM transcript_messages").unwrap();
        let ids = rows.query_map([], OneValue::read).unwrap().map(Result::unwrap);
        ids.filter(|id| !finder.corpus.knows(*id)).count()
    }

    /// Reads every message a search could want and hasn't read, so the first broad search needn't. Searches carry on
    /// meanwhile with what's been read. Ends early, with nothing to undo, once `wanted` says no, a deletion empties
    /// what was read, or a read fails.
    pub(crate) fn warm_search(&self, wanted: &(dyn Fn() -> bool + Sync)) -> Result<(), StoreError> {
        let pass = Pass::new(self, wanted);
        // Two readers took about a third off the wait for a quarter more processor time. More gained less for more.
        std::thread::scope(|threads| {
            let other = threads.spawn(|| pass.read());
            let first = pass.read();
            let second = other.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            first.and(second)
        })
    }
}

pub(super) struct Pass<'a> {
    store: &'a Store,
    /// What `Finder::emptied` was as the pass began.
    emptied: u64,
    /// The last index row a reader took.
    claimed: Mutex<i64>,
    wanted: &'a (dyn Fn() -> bool + Sync),
}

impl<'a> Pass<'a> {
    pub(super) fn new(store: &'a Store, wanted: &'a (dyn Fn() -> bool + Sync)) -> Self {
        Self { store, emptied: *lock(&store.finder).emptied.borrow(), claimed: Mutex::new(0), wanted }
    }

    /// On a separate connection, so only handing over a batch holds up a search.
    fn read(&self) -> Result<(), StoreError> {
        let conn = self.store.database.read_only()?;
        while (self.wanted)() {
            let Some(ids) = self.claim(&conn)? else { break };
            let rows = messages(&conn, &ids)?;
            if !self.merge(&rows) {
                break;
            }
        }
        Ok(())
    }

    /// The next rows of the index that nothing has read. `None` at its end, or once the pass is out of date.
    pub(super) fn claim(&self, conn: &Connection) -> Result<Option<Vec<i64>>, StoreError> {
        let mut ids = {
            let mut claimed = self.claimed.lock();
            let mut stmt =
                conn.prepare_cached("SELECT id FROM transcript_messages WHERE id>?1 ORDER BY id LIMIT ?2")?;
            let ids = stmt.query_map((*claimed, BATCH), OneValue::read)?.collect::<rusqlite::Result<Vec<i64>>>()?;
            let Some(last) = ids.last() else { return Ok(None) };
            *claimed = *last;
            ids
        };
        let finder = lock(&self.store.finder);
        if *finder.emptied.borrow() != self.emptied {
            return Ok(None);
        }
        ids.retain(|id| !finder.corpus.knows(*id));
        Ok(Some(ids))
    }

    /// False for rows read before a deletion, any of which may since have gone to another message.
    pub(super) fn merge(&self, rows: &[Loaded]) -> bool {
        let mut finder = lock(&self.store.finder);
        if *finder.emptied.borrow() != self.emptied {
            return false;
        }
        for row in rows {
            finder.corpus.keep(row);
        }
        // A search that began waiting meanwhile goes before this pass's next batch.
        MutexGuard::unlock_fair(finder);
        true
    }
}
