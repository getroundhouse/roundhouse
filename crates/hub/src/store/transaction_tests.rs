use std::time::Instant;

use rusqlite::Connection;

use super::tests::open_in;
use super::{OneValue, StoreError, lock};

fn check_syncs(conn: &Connection) {
    let journal: String = conn.pragma_query_value(None, "journal_mode", OneValue::read).unwrap();
    assert_eq!(journal, "wal");
    let read = |name: &str| -> i64 { conn.pragma_query_value(None, name, OneValue::read).unwrap() };
    assert_eq!(read("synchronous"), 2, "FULL");
    assert_eq!(read("fullfsync"), 0);
    assert_eq!(read("checkpoint_fullfsync"), 1, "whichever connection closes last can checkpoint");
}

#[test]
fn every_connection_uses_full_sync_and_only_checkpoints_request_a_drive_flush() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_in(dir.path());
    check_syncs(&lock(&store.reader));
    check_syncs(&lock(&store.finder).conn);
    check_syncs(&lock(&store.writer));
    store
        .transaction(|tx| {
            check_syncs(tx);
            tx.execute("CREATE TABLE entries (name TEXT)", [])?;
            Ok(())
        })
        .unwrap();

    let failed = store.transaction(|tx| {
        check_syncs(tx);
        tx.execute("INSERT INTO entries VALUES ('unfinished')", [])?;
        Err::<(), _>(StoreError::ProviderUnavailable)
    });
    assert!(matches!(failed, Err(StoreError::ProviderUnavailable)));
    let writer = lock(&store.writer);
    check_syncs(&writer);
    let count: i64 = writer.query_row("SELECT COUNT(*) FROM entries", [], OneValue::read).unwrap();
    assert_eq!(count, 0);
}

#[test]
fn only_an_authorized_edit_with_time_left_can_write() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_in(dir.path());
    let write = |_: &rusqlite::Transaction<'_>| -> Result<(), StoreError> { panic!("edit was admitted") };
    let expired = store.transaction_until(Instant::now(), || Ok(()), write).unwrap();
    assert_eq!(expired, Err(rrpc::Error::Timeout));
    let until = Instant::now() + protocol::client_to_hub::RPC_TIMEOUT;
    let refused = store.transaction_until(until, || Err(rrpc::Error::Unauthorized), write).unwrap();
    assert_eq!(refused, Err(rrpc::Error::Unauthorized));

    store
        .transaction_until(
            until,
            || Ok(()),
            |tx| {
                check_syncs(tx);
                Ok(())
            },
        )
        .unwrap()
        .unwrap();
}
