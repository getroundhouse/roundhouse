use std::path::Path;

use rusqlite::Connection;

use super::super::{KNOWN, migrate_to, open_connection};

/// Holding a repo. Keep what this returns open, and what it wrote stays in the WAL, as it does when a hub is killed.
pub(super) fn older_database(path: &Path, backups: &Path, version: usize) -> Connection {
    if version == KNOWN {
        crate::store::migrated::copy_to(path);
    }
    let mut conn = open_connection(path).unwrap();
    migrate_to(&mut conn, Some(backups), version).unwrap();
    if version == KNOWN {
        conn.execute_batch(
            "INSERT INTO projects (id,name,created_at_ms) VALUES ('r','repo',0);
            INSERT INTO repositories (id,project_id,position,name,path) VALUES ('repo-r','r',0,'repo','/repo');",
        )
        .unwrap();
    } else {
        conn.execute("INSERT INTO repos (id, name, path, created_at_ms) VALUES ('r', 'repo', '/repo', 0)", []).unwrap();
    }
    conn
}

/// Makes the database at `path` from a dump as `sqlite3 .dump` wrote it, opened as the hub opens one, and closed, so
/// the file is whole.
pub(super) fn made_from(path: &Path, dump: &str) {
    let conn = open_connection(path).unwrap();
    conn.execute_batch(dump).unwrap();
    drop(conn);
}
