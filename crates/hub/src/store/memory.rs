//! In-memory SQLite stores backed by SQLite's `memdb` VFS, sharing one RAM database across `writer`, `reader`, and
//! `finder` without disk IO or `F_FULLFSYNC`.

use std::path::Path;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags};

use super::schema::{migrate, open_memdb_connection};
use super::{Store, StoreError};
use crate::clock::Clock;

static NEXT_MEMDB: AtomicU64 = AtomicU64::new(0);
static TEMPLATE: LazyLock<Mutex<Option<Connection>>> = LazyLock::new(|| Mutex::new(None));

impl Store {
    /// Opens a fresh in-memory `memdb` store hydrated from a cached migrated template via RAM-to-RAM SQLite backup.
    /// The template itself loads from a cross-process kept file (`process::testing::kept`) so cold `nextest` processes
    /// also skip re-running migrations. Every copy shares the hub ID chosen when the template was migrated; tests of
    /// that migration itself can use [`Store::in_memory_fresh`].
    pub fn in_memory(clock: Clock) -> Result<Self, StoreError> {
        let uri = next_uri();
        let mut writer = open_memdb_connection(&uri)?;
        copy_template_into(&mut writer)?;
        open_rest(&uri, writer, clock)
    }

    /// Opens a fresh in-memory `memdb` store by running migrations directly, bypassing the cached template.
    pub fn in_memory_fresh(clock: Clock) -> Result<Self, StoreError> {
        let uri = next_uri();
        let mut writer = open_memdb_connection(&uri)?;
        migrate(&mut writer, Path::new(""))?;
        open_rest(&uri, writer, clock)
    }
}

fn next_uri() -> String {
    let id = NEXT_MEMDB.fetch_add(1, Ordering::Relaxed);
    format!("file:/rh-memdb-{id}?vfs=memdb")
}

fn copy_template_into(dest: &mut Connection) -> Result<(), StoreError> {
    let mut slot = TEMPLATE.lock();
    if slot.is_none() {
        *slot = Some(build_template()?);
    }
    if let Some(template) = slot.as_ref() {
        let backup = Backup::new(template, dest)?;
        backup.step(-1)?;
    }
    Ok(())
}

fn build_template() -> Result<Connection, StoreError> {
    let mut template = Connection::open_in_memory()?;
    let kept = process::testing::kept("migrated-memdb.db", |path| {
        let mut conn = Connection::open(path).map_err(std::io::Error::other)?;
        conn.pragma_update(None, "synchronous", "OFF").map_err(std::io::Error::other)?;
        conn.pragma_update(None, "journal_mode", "MEMORY").map_err(std::io::Error::other)?;
        migrate(&mut conn, &path.with_extension("backups")).map_err(std::io::Error::other)?;
        Ok(())
    });
    if let Some(path) = kept {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        if let Ok(source) = Connection::open_with_flags(path, flags) {
            let backup = Backup::new(&source, &mut template)?;
            backup.step(-1)?;
            drop(backup);
            return Ok(template);
        }
    }
    migrate(&mut template, Path::new(""))?;
    Ok(template)
}

fn open_rest(uri: &str, writer: Connection, clock: Clock) -> Result<Store, StoreError> {
    let reader = open_memdb_connection(uri)?;
    let finder = open_memdb_connection(uri)?;
    Ok(Store {
        writer: Mutex::new(writer),
        reader: Mutex::new(reader),
        finder: Mutex::new(finder),
        clock,
        durable: false,
    })
}

#[cfg(test)]
mod tests {
    use protocol::event::{EventBody, NoticeLevel};
    use protocol::model::{RepoId, Seq, SessionId};

    use super::*;
    use crate::store::tests::{idle_session, workspace_w};
    use crate::store::{WorkspacePlacement, lock};

    #[test]
    fn memdb_shares_state_across_writer_reader_and_finder_and_isolates_stores() {
        let clock = Clock::fixed(1_700_000_000_000);
        let first = Store::in_memory(clock.clone()).unwrap();
        let second = Store::in_memory(Clock::fixed(1_700_000_060_000)).unwrap();
        let repo = RepoId::from("r");
        let session = SessionId::from("s");
        first.add_repo(&repo, "repo", "/repo", clock.now_ms()).unwrap();
        first
            .insert_workspace(&workspace_w(clock.now_ms()), &WorkspacePlacement::local_checkout("/repo"), None)
            .unwrap();
        first.insert_session(&idle_session(clock.now_ms()), None).unwrap();

        let body = EventBody::Notice { level: NoticeLevel::Info, message: "needle in memdb".into(), subagent: None };
        let recorded = first.append(&session, None, &body, None, None, None).unwrap();
        assert_eq!(recorded.event.ts_ms, 1_700_000_000_000);
        assert_eq!(first.read_events(&session, Seq::new(1), 10, u64::MAX, false).unwrap().len(), 1);
        let needle = protocol::find::Needle::new("needle").unwrap();
        assert_eq!(first.find_events(&session, None, &needle).unwrap().places.len(), 1);
        assert!(second.list_repos().unwrap().is_empty(), "separate memdb URIs stay isolated");
        // Verify lasting writes skip fullfsync pragma toggling when non-durable.
        let fullfsync: i64 =
            lock(&first.writer).pragma_query_value(None, "fullfsync", super::super::OneValue::read).unwrap();
        assert_eq!(fullfsync, 0);
    }

    #[test]
    fn clock_advances_and_controls_store_timestamps() {
        let clock = Clock::fixed(10_000);
        let store = Store::in_memory(clock.clone()).unwrap();
        let repo = RepoId::from("r");
        let session = SessionId::from("s");
        store.add_repo(&repo, "repo", "/repo", 10_000).unwrap();
        store.insert_workspace(&workspace_w(10_000), &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
        store.insert_session(&idle_session(10_000), None).unwrap();

        let body = EventBody::Notice { level: NoticeLevel::Info, message: "a".into(), subagent: None };
        assert_eq!(store.append(&session, None, &body, None, None, None).unwrap().event.ts_ms, 10_000);
        assert_eq!(clock.advance(5_000), 15_000);
        assert_eq!(store.append(&session, None, &body, None, None, None).unwrap().event.ts_ms, 15_000);
        clock.set(42_000);
        assert_eq!(store.append(&session, None, &body, None, None, None).unwrap().event.ts_ms, 42_000);
    }

    #[test]
    fn seed_events_preserves_seq_place_and_subagent_and_prompt_invariants() {
        let store = Store::in_memory(Clock::fixed(20_000)).unwrap();
        let repo = RepoId::from("r");
        let session = SessionId::from("s");
        store.add_repo(&repo, "repo", "/repo", 10_000).unwrap();
        store.insert_workspace(&workspace_w(10_000), &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
        store.insert_session(&idle_session(10_000), None).unwrap();

        let events = vec![
            (
                11_000,
                EventBody::UserPrompt {
                    client_msg_id: None,
                    prompt: protocol::prompt::Prompt::new("first"),
                    from: protocol::prompt::PromptFrom::Person,
                },
            ),
            (12_000, EventBody::PromptTaken { prompt: Seq::new(1) }),
            (
                13_000,
                EventBody::UserPrompt {
                    client_msg_id: None,
                    prompt: protocol::prompt::Prompt::new("second"),
                    from: protocol::prompt::PromptFrom::Person,
                },
            ),
        ];
        let recorded = store.seed_events(&session, &events).unwrap();
        assert_eq!(recorded.len(), 3);
        assert_eq!(recorded[0].seq, Seq::new(1));
        assert_eq!(recorded[2].seq, Seq::new(3));
        assert_eq!(recorded[2].ts_ms, 13_000);
        let stored = store.get_session(&session).unwrap().session;
        assert_eq!(stored.last_seq, Seq::new(3));
        assert_eq!(stored.updated_at_ms, 13_000);
        assert_eq!(stored.untaken.unwrap_or_default(), vec![Seq::new(3)], "PromptTaken settled seq 1, leaving seq 3");
    }
}
