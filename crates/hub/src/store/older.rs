use std::path::Path;

use super::{Store, schema};

/// Opened on a database that a build with only the first `version` migrations left, holding the repository `r`, its
/// workspace `w`, and `rows`, which are written with that build's columns.
pub(crate) fn store_from_before(dir: &Path, version: usize, rows: &str) -> Store {
    drop(with_rows(dir, version, rows));
    Store::open(&dir.join("hub.db"), &dir.join("backups")).unwrap()
}

pub(crate) fn with_rows(dir: &Path, version: usize, rows: &str) -> rusqlite::Connection {
    let mut conn = schema::open_connection(&dir.join("hub.db")).unwrap();
    schema::migrate_to(&mut conn, Some(&dir.join("backups")), version).unwrap();
    let repo_and_workspace = "
        INSERT INTO repos (id, name, path, created_at_ms) VALUES ('r', 'repo', '/repo', 0);
        INSERT INTO workspaces (id, repo_id, name, branch, status, provider, instance_id, created_at_ms)
            VALUES ('w', 'r', 'alder', 'alder', 'ready', 'local', 'w', 0);
    ";
    conn.execute_batch(&format!("{repo_and_workspace}{rows}")).unwrap();
    conn
}

/// Opened on a database that a build with only the first `version` migrations left, holding only what those make, such
/// as the hub's settings, for a version whose build had no table [`store_from_before`] writes to.
pub(crate) fn empty_store_from_before(dir: &Path, version: usize) -> Store {
    let (path, backups) = (dir.join("hub.db"), dir.join("backups"));
    let mut conn = schema::open_connection(&path).unwrap();
    schema::migrate_to(&mut conn, Some(&backups), version).unwrap();
    drop(conn);
    Store::open(&path, &backups).unwrap()
}
