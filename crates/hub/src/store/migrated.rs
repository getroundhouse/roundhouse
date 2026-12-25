//! A database every migration has run on, so a test's store starts as a copy of it rather than running them all.
//!
//! nextest starts a process for each test, so it's kept beside the test binary instead, named for the build of the
//! binary, as [`process::testing::kept`] has it, and each process reads it.

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use super::{Store, StoreError, schema};

/// Any other build is another binary, so it can't read what one with other migrations kept, and when one of this
/// build's migrations fails, so does every test that would copy it.
///
/// Every copy has the hub ID a migration chose at random for this one, so a test of what that migration gives opens its
/// own store with [`Store::open`].
static MIGRATED: LazyLock<Vec<u8>> = LazyLock::new(|| {
    process::testing::raise_open_file_limit();
    let kept = process::testing::kept("migrated.db", |path| migrate(path).map_err(io::Error::other));
    if let Some(bytes) = kept.and_then(|path| fs::read(path).ok()) {
        return bytes;
    }
    // Made where nothing else looks, and let go of once it's read.
    let dir = std::env::temp_dir().join(format!("hub-migrating-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("couldn't make {}: {e}", dir.display()));
    let path = dir.join("hub.db");
    migrate(&path).unwrap_or_else(|e| panic!("couldn't make a database with every migration: {e}"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("couldn't read {}: {e}", path.display()));
    let _ = fs::remove_dir_all(dir);
    bytes
});

/// Writes a migrated database at `path`, unless a database is there already, as when a test opens its store again, or
/// opens one an older build left. Only this user can open it, as with the database the hub makes.
pub(crate) fn copy_to(path: &Path) {
    let migrated: &[u8] = &MIGRATED;
    match private_files::file_options().write(true).create_new(true).open(path) {
        Ok(mut file) => file.write_all(migrated).unwrap_or_else(|e| panic!("couldn't write {}: {e}", path.display())),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
        Err(e) => panic!("couldn't make {}: {e}", path.display()),
    }
}

/// Puts a migrated database in a data directory made as the hub makes it, unless one is there, so the hub finds
/// nothing to migrate. For a test that starts a hub from outside and isn't about what the migrations make. Every hub
/// given one has the same ID.
#[cfg(any(test, feature = "testing"))]
pub fn give_a_migrated_database(paths: &protocol::paths::Paths) {
    let dir = &paths.data_dir;
    private_files::create_dir_all(dir).unwrap_or_else(|e| panic!("couldn't make {}: {e}", dir.display()));
    copy_to(&paths.database);
}

/// A database for [`Store::in_memory`] to start as a copy of. `None` when nothing can be kept beside the binary, and
/// each store runs the migrations itself.
pub fn migrated_for_memory() -> Option<&'static Path> {
    static KEPT: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
        process::testing::raise_open_file_limit();
        process::testing::kept("migrated-memdb.db", |path| {
            let mut conn = schema::open_connection(path).map_err(io::Error::other)?;
            // Only ever copied, so it's made without what keeps a database whole through a crash.
            conn.pragma_update(None, "synchronous", "OFF").map_err(io::Error::other)?;
            conn.pragma_update(None, "journal_mode", "MEMORY").map_err(io::Error::other)?;
            schema::migrate(&mut conn, None).map_err(io::Error::other)
        })
    });
    KEPT.as_deref()
}

/// Migrates the database at `path`, with what's in its log moved into it once its store has closed. A database made
/// from nothing has nothing to back up.
fn migrate(path: &Path) -> Result<(), StoreError> {
    drop(Store::open(path, &path.with_extension("backups"))?);
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    assert!(!Path::new(&log).exists(), "the store's log is left beside it, so the database isn't whole");
    Ok(())
}
