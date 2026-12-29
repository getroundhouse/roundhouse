use std::path::Path;

use rusqlite::params;

use super::schema::Database;
use super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock};

columns! {
    /// What a paired device's row holds.
    struct PairedColumns { key, paired_at_ms, last_seen_ms }
}

/// When a client that paired did, and was last seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PairedTimes {
    pub(crate) paired_at_ms: i64,
    pub(crate) last_seen_ms: i64,
}

/// Whether any client had paired when the last hub left the database at `path`, which may still need updating. One that
/// can't be read has none.
pub(crate) fn paired_before(path: &Path) -> bool {
    let paired = || Database::File(path.to_path_buf()).read_only()?.query_row(ANY_PAIRED, [], OneValue::read);
    paired().unwrap_or(false)
}

const ANY_PAIRED: &str = "SELECT EXISTS (SELECT 1 FROM paired_devices)";

impl Store {
    /// Notes that the client with this key paired, as `paired_devices` says. One that pairs again keeps when it first
    /// did.
    pub(crate) fn add_paired_device(&self, key: &str, at_ms: i64) -> Result<(), StoreError> {
        let sql = "INSERT INTO paired_devices (key, paired_at_ms, last_seen_ms) VALUES (?1, ?2, ?2)
                   ON CONFLICT (key) DO UPDATE SET last_seen_ms = ?2";
        lock(&self.writer).execute(sql, params![key, at_ms])?;
        Ok(())
    }

    /// Notes when a client that paired was last seen. Nothing for a key that didn't pair.
    pub(crate) fn paired_device_seen(&self, key: &str, at_ms: i64) -> Result<(), StoreError> {
        lock(&self.writer).execute("UPDATE paired_devices SET last_seen_ms = ? WHERE key = ?", params![at_ms, key])?;
        Ok(())
    }

    /// When each client that paired did, and was last seen, by key.
    pub(crate) fn paired_times(&self) -> Result<std::collections::HashMap<String, PairedTimes>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!("SELECT {} FROM paired_devices", PairedColumns::LIST))?;
        let rows = statement.query_map([], |row| {
            let c = PairedColumns::at(0);
            Ok((
                row.at::<String>(c.key)?,
                PairedTimes { paired_at_ms: row.at(c.paired_at_ms)?, last_seen_ms: row.at(c.last_seen_ms)? },
            ))
        })?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    /// Whether any client has paired and not been revoked since, which is what a hub reaches its relay for as it
    /// starts.
    pub(crate) fn has_paired_devices(&self) -> Result<bool, StoreError> {
        Ok(lock(&self.reader).query_row(ANY_PAIRED, [], OneValue::read)?)
    }

    pub(crate) fn remove_paired_device(&self, key: &str) -> Result<bool, StoreError> {
        Ok(lock(&self.writer).execute("DELETE FROM paired_devices WHERE key = ?", [key])? > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_that_paired_is_noted_once_with_when_it_did() {
        let dir = tempfile::tempdir().unwrap();
        let store = super::super::tests::open_in(dir.path());
        assert!(!store.has_paired_devices().unwrap());

        store.add_paired_device("k", 5).unwrap();
        store.add_paired_device("k", 9).unwrap();
        store.paired_device_seen("k", 12).unwrap();
        store.paired_device_seen("other", 12).unwrap();

        assert!(store.has_paired_devices().unwrap());
        let times = store.paired_times().unwrap();
        assert_eq!(times.len(), 1);
        assert_eq!(times["k"], PairedTimes { paired_at_ms: 5, last_seen_ms: 12 });
        assert!(store.remove_paired_device("k").unwrap());
        assert!(!store.has_paired_devices().unwrap());
    }
}
