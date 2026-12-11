use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use parking_lot::Mutex;
use rusqlite::Connection;
use tracing::warn;

use super::failure::Failure;
use super::parts::{Part, prepared_or_emptied};

/// The hub before this one writes a few rows at a time as it stops, so this is reached only where it's stuck.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Writes wait for no sync, since a power cut that takes the last of them back loses only what can be read again.
pub(crate) struct CacheFile {
    /// `None` where the file can't be opened, so what it would keep is only in memory.
    conn: Mutex<Option<Connection>>,
    /// The parts whose tables are of this build's form. Only these are read and written.
    prepared: Vec<&'static str>,
}

#[derive(Debug, thiserror::Error)]
enum OpenError {
    #[error("making it: {0}")]
    Making(#[from] std::io::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}

impl OpenError {
    /// One that couldn't be made or opened for writing can't be used, which says nothing of what's in it.
    fn failure(&self) -> Failure {
        match self {
            Self::Making(_) => Failure::Unusable,
            Self::Sqlite(error) => Failure::of(error),
        }
    }
}

impl CacheFile {
    pub(crate) fn open(path: &Path, parts: &[&Part]) -> Self {
        Self::open_waiting(path, parts, BUSY_TIMEOUT)
    }

    /// A part whose tables can't be made is emptied and made again. Only a file SQLite says isn't a database, or is
    /// damaged, is made again. One that can't be opened for any other reason is left as it is, unread and unwritten
    /// until the hub starts again, since it can hold what nothing else has.
    pub(super) fn open_waiting(path: &Path, parts: &[&Part], busy_timeout: Duration) -> Self {
        let error = match opened(path, parts, busy_timeout) {
            Ok(opened) => return Self::of(opened),
            Err(error) => error,
        };
        match error.failure() {
            Failure::Broken => {
                warn!(
                    name: "cache.file_remade",
                    path = %path.display(),
                    %error,
                    "Making the cache's file again, since it couldn't be read"
                );
            }
            Failure::Busy => {
                warn!(
                    name: "cache.file_held",
                    path = %path.display(),
                    %error,
                    "Leaving the cache's file unread and unwritten until the hub starts again, since another holds it"
                );
                return Self::in_memory_alone();
            }
            Failure::Unusable | Failure::Other => {
                warn!(
                    name: "cache.file_unopened",
                    path = %path.display(),
                    %error,
                    "Leaving the cache's file as it is, unread and unwritten until the hub starts again, since it \
                     couldn't be opened"
                );
                return Self::in_memory_alone();
            }
        }
        for path in [path.to_path_buf(), suffixed(path, "-wal"), suffixed(path, "-shm")] {
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                warn!(name: "cache.file_unremoved", path = %path.display(), %error, "Couldn't remove a cache's file");
            }
        }
        match opened(path, parts, busy_timeout) {
            Ok(opened) => Self::of(opened),
            Err(error) => {
                warn!(
                    name: "cache.file_in_memory",
                    path = %path.display(),
                    %error,
                    "Keeping only in memory what a cache's file would keep, since it can't be made again"
                );
                Self::in_memory_alone()
            }
        }
    }

    fn of((conn, prepared): (Connection, Vec<&'static str>)) -> Self {
        Self { conn: Mutex::new(Some(conn)), prepared }
    }

    pub(crate) fn in_memory_alone() -> Self {
        Self { conn: Mutex::new(None), prepared: Vec::new() }
    }

    /// `None` where `part`'s tables weren't made. Blocks on the file, and on whatever else is using it meanwhile.
    pub(crate) fn with<T>(
        &self,
        part: &Part,
        f: impl FnOnce(&mut Connection) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<Option<T>> {
        if !self.prepared.contains(&part.name) {
            return Ok(None);
        }
        let mut conn = self.conn.lock();
        conn.as_mut().map(f).transpose()
    }
}

fn opened(path: &Path, parts: &[&Part], busy_timeout: Duration) -> Result<(Connection, Vec<&'static str>), OpenError> {
    // Made here so it has its mode before SQLite opens it, which gives its -wal and -shm files the same one, since what
    // GitHub says of a private repository is private too, and so is what a workspace holds.
    private_files::file_options().create(true).append(true).open(path)?;
    let mut conn = Connection::open(path)?;
    // Before anything reads it, since the hub before this one, from another build, can still be using it as this one
    // starts.
    conn.busy_timeout(busy_timeout)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    let mut prepared = Vec::new();
    for part in parts {
        let Err(error) = prepared_or_emptied(&mut conn, part.name, part.prepare, part.empty) else {
            prepared.push(part.name);
            continue;
        };
        match Failure::of(&error) {
            // What a part can't read or write, the others can't either.
            Failure::Broken | Failure::Unusable => return Err(error.into()),
            Failure::Busy => {
                warn!(
                    name: "cache.part_held",
                    part = part.name,
                    path = %path.display(),
                    %error,
                    "Leaving a part of the cache's file unread and unwritten until the hub starts again, since \
                     another holds the file"
                );
            }
            Failure::Other => {
                warn!(
                    name: "cache.part_unmade",
                    part = part.name,
                    path = %path.display(),
                    %error,
                    "Leaving a part of the cache's file unread and unwritten, since its tables can't be made even \
                     once emptied"
                );
            }
        }
    }
    Ok((conn, prepared))
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}
