//! In-memory SQLite stores backed by SQLite's `memdb` VFS, sharing one RAM database across `writer`, `reader`, and
//! `finder` without `F_FULLFSYNC`.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags};

use super::schema::{Database, migrate, open_memdb_connection};
use super::search::Finder;
use super::{Store, StoreError};
use crate::clock::Clock;

static NEXT_MEMDB: AtomicU64 = AtomicU64::new(0);

impl Store {
    /// Opens a store in RAM, as a copy of the database at `copy_of`, which every one of this build's migrations has run
    /// on, or as a new database that runs them all.
    pub fn in_memory(clock: Clock, copy_of: Option<&Path>) -> Result<Self, StoreError> {
        let uri = next_uri();
        let mut writer = open_memdb_connection(&uri)?;
        match copy_of {
            Some(path) => copy_into(path, &mut writer)?,
            None => migrate(&mut writer, None)?,
        }
        open_rest(&uri, writer, clock)
    }
}

fn next_uri() -> String {
    let id = NEXT_MEMDB.fetch_add(1, Ordering::Relaxed);
    format!("file:/rh-memdb-{id}?vfs=memdb")
}

/// Only reads `path`, so other stores can copy it at once.
fn copy_into(path: &Path, dest: &mut Connection) -> Result<(), StoreError> {
    let source = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    Backup::new(&source, dest)?.step(-1)?;
    Ok(())
}

fn open_rest(uri: &str, writer: Connection, clock: Clock) -> Result<Store, StoreError> {
    let reader = open_memdb_connection(uri)?;
    let finder = open_memdb_connection(uri)?;
    Ok(Store {
        writer: Mutex::new(writer),
        reader: Mutex::new(reader),
        finder: Mutex::new(Finder::new(finder)),
        database: Database::Memory(uri.to_owned()),
        clock,
        project_changes: tokio::sync::watch::Sender::new(()),
        sidebar_changes: tokio::sync::watch::Sender::new(()),
        grant_changes: tokio::sync::watch::Sender::new(()),
        durable: false,
    })
}

#[cfg(test)]
mod tests {
    use protocol::event::{EventBody, NoticeLevel};
    use protocol::model::{ProjectId, Seq, SessionId};

    use super::*;
    use crate::store::tests::{idle_session, workspace_w};
    use crate::store::{WorkspacePlacement, lock, migrated_for_memory};

    #[test]
    fn memdb_shares_state_across_writer_reader_and_finder_and_isolates_stores() {
        let clock = Clock::fixed(1_700_000_000_000);
        let first = Store::in_memory(clock.clone(), migrated_for_memory()).unwrap();
        let second = Store::in_memory(Clock::fixed(1_700_000_060_000), None).unwrap();
        let repo = ProjectId::from("r");
        let session = SessionId::from("s");
        first.add_project(&repo, &"repo-r".into(), "repo", "/repo", clock.now_ms()).unwrap();
        first
            .insert_workspace(&workspace_w(clock.now_ms()), &WorkspacePlacement::local_checkout("/repo"), None)
            .unwrap();
        first.insert_session(&idle_session(clock.now_ms()), None).unwrap();

        let body = EventBody::Notice { level: NoticeLevel::Info, message: "needle in memdb".into(), subagent: None };
        let recorded = first.append(&session, None, &body, None, None, None).unwrap();
        assert_eq!(recorded.event.ts_ms, 1_700_000_000_000);
        assert_eq!(first.read_events(&session, Seq::new(1), 10, u64::MAX, false).unwrap().len(), 1);
        let found = crate::store::find::page(&first, None, "needle").unwrap();
        assert!(matches!(found, protocol::client::reader::Matches::Found {hits, ..} if hits.len() == 1));
        assert!(second.list_projects().unwrap().is_empty(), "separate memdb URIs stay isolated");
        // Verify lasting writes skip fullfsync pragma toggling when non-durable.
        let fullfsync: i64 =
            lock(&first.writer).pragma_query_value(None, "fullfsync", super::super::OneValue::read).unwrap();
        assert_eq!(fullfsync, 0);
    }

    #[test]
    fn clock_advances_and_controls_store_timestamps() {
        let clock = Clock::fixed(10_000);
        let store = Store::in_memory(clock.clone(), migrated_for_memory()).unwrap();
        let repo = ProjectId::from("r");
        let session = SessionId::from("s");
        store.add_project(&repo, &"repo-r".into(), "repo", "/repo", 10_000).unwrap();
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
        let store = Store::in_memory(Clock::fixed(20_000), migrated_for_memory()).unwrap();
        let repo = ProjectId::from("r");
        let session = SessionId::from("s");
        store.add_project(&repo, &"repo-r".into(), "repo", "/repo", 10_000).unwrap();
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
