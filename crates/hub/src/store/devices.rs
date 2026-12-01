//! Devices paired with the hub, and the hashes of their tokens.

use protocol::model::DeviceId;
use protocol::pairing::{Device, DeviceToken};
use rusqlite::{OptionalExtension, Row, params};

use super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock};

/// A token's SHA-256, which is all the hub keeps of it. A token is 32 random bytes, so a hash with no salt is as
/// hard to reverse as guessing the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TokenHash([u8; 32]);

impl TokenHash {
    pub(crate) fn of(token: &DeviceToken) -> TokenHash {
        let digest = ring::digest::digest(&ring::digest::SHA256, token.as_str().as_bytes());
        let mut hash = [0; 32];
        hash.copy_from_slice(digest.as_ref());
        TokenHash(hash)
    }
}

columns! {
    /// What a device's row holds, as it's written and read, and its token's hash, which is only written.
    struct DeviceColumns { id, name, paired_at_ms, last_seen_ms }
    written as DeviceValues with { token_sha256 }
}

columns! {
    /// What a paired device's row holds.
    struct PairedColumns { key, paired_at_ms, last_seen_ms }
}

fn device_from_row(row: &Row<'_>) -> rusqlite::Result<Device> {
    let c = DeviceColumns::at(0);
    Ok(Device {
        id: row.at::<String>(c.id)?.into(),
        name: row.at(c.name)?,
        paired_at_ms: row.at(c.paired_at_ms)?,
        last_seen_ms: row.at(c.last_seen_ms)?,
        connections: 0,
    })
}

/// When a client that paired did, and was last seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PairedTimes {
    pub(crate) paired_at_ms: i64,
    pub(crate) last_seen_ms: i64,
}

impl Store {
    /// Notes that the client with this key paired, as `paired_devices` says. One that pairs again keeps when it first did.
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

    /// Whether any client has paired and not been revoked since, which is what a hub reaches its relay for as it starts.
    pub(crate) fn has_paired_devices(&self) -> Result<bool, StoreError> {
        Ok(lock(&self.reader).query_row("SELECT EXISTS (SELECT 1 FROM paired_devices)", [], OneValue::read)?)
    }

    pub(crate) fn remove_paired_device(&self, key: &str) -> Result<bool, StoreError> {
        Ok(lock(&self.writer).execute("DELETE FROM paired_devices WHERE key = ?", [key])? > 0)
    }

    pub(crate) fn add_device(&self, device: &Device, token: &TokenHash) -> Result<(), StoreError> {
        let values = DeviceValues {
            id: &device.id.as_str(),
            name: &device.name,
            paired_at_ms: &device.paired_at_ms,
            last_seen_ms: &device.last_seen_ms,
            token_sha256: &token.0,
        };
        lock(&self.writer).execute(&format!("INSERT INTO devices {}", DeviceValues::INSERT), values.params())?;
        Ok(())
    }

    /// The device this token belongs to, if one does.
    pub(crate) fn device_with_token(&self, token: &TokenHash) -> Result<Option<Device>, StoreError> {
        let query = format!("SELECT {} FROM devices WHERE token_sha256 = ?", DeviceColumns::LIST);
        Ok(lock(&self.reader).query_row(&query, [&token.0[..]], device_from_row).optional()?)
    }

    /// Whether the device is still paired.
    pub(crate) fn device_seen(&self, id: &DeviceId, at_ms: i64) -> Result<bool, StoreError> {
        let sql = "UPDATE devices SET last_seen_ms = ? WHERE id = ?";
        Ok(lock(&self.writer).execute(sql, params![at_ms, id.as_str()])? > 0)
    }

    /// In the order they were paired.
    pub(crate) fn list_devices(&self) -> Result<Vec<Device>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement =
            conn.prepare_cached(&format!("SELECT {} FROM devices ORDER BY paired_at_ms, id", DeviceColumns::LIST))?;
        let rows = statement.query_map([], device_from_row)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub(crate) fn has_devices(&self) -> Result<bool, StoreError> {
        Ok(lock(&self.reader).query_row("SELECT EXISTS (SELECT 1 FROM devices)", [], OneValue::read)?)
    }

    /// Whether there was one to remove.
    pub(crate) fn remove_device(&self, id: &DeviceId) -> Result<bool, StoreError> {
        Ok(lock(&self.writer).execute("DELETE FROM devices WHERE id = ?", [id.as_str()])? > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, paired_at_ms: i64) -> Device {
        Device {
            id: id.into(),
            name: format!("{id}'s phone"),
            paired_at_ms,
            last_seen_ms: paired_at_ms,
            connections: 0,
        }
    }

    #[test]
    fn a_device_is_found_by_its_token_until_it_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = super::super::tests::open_in(dir.path());
        let token = DeviceToken::from("token");
        store.add_device(&device("a", 1), &TokenHash::of(&token)).unwrap();

        assert!(store.device_seen(&"a".into(), 5).unwrap());

        let found = store.device_with_token(&TokenHash::of(&token)).unwrap();
        assert_eq!(found, Some(Device { last_seen_ms: 5, ..device("a", 1) }));
        assert_eq!(store.device_with_token(&TokenHash::of(&DeviceToken::from("other"))).unwrap(), None);
        assert!(store.remove_device(&"a".into()).unwrap());
        assert_eq!(store.device_with_token(&TokenHash::of(&token)).unwrap(), None);
        assert!(!store.remove_device(&"a".into()).unwrap());
        assert!(!store.device_seen(&"a".into(), 6).unwrap());
        assert!(!store.has_devices().unwrap());
    }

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

    #[test]
    fn only_the_hash_of_a_token_is_stored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hub.db");
        let store = super::super::tests::open_in(dir.path());

        store.add_device(&device("a", 1), &TokenHash::of(&DeviceToken::from("plain-token-text"))).unwrap();
        store.add_device(&device("b", 2), &TokenHash::of(&DeviceToken::from("another"))).unwrap();

        assert_eq!(store.list_devices().unwrap(), vec![device("a", 1), device("b", 2)]);
        drop(store);
        let bytes = std::fs::read(&path).unwrap();
        let wal = std::fs::read(path.with_extension("db-wal")).unwrap_or_default();
        let has = |haystack: &[u8]| haystack.windows(16).any(|window| window == b"plain-token-text");
        assert!(!has(&bytes) && !has(&wal));
    }
}
