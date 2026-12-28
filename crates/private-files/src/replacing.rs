use std::io::{self, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static MADE: AtomicU64 = AtomicU64::new(0);

/// Writes the file at `path` whole, and has it last through a power cut. A reader sees the old file or the new one,
/// never part of one. On Windows too, since Rust opens a file to read sharing its deletion, so a reader holding it open
/// doesn't stop the rename.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let partial = path.with_extension("partial");
    // One that a crash left could have other permissions, which writing to it would keep.
    match std::fs::remove_file(&partial) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        removed => removed?,
    }
    let mut file = crate::file_options().write(true).create_new(true).open(&partial)?;
    file.write_all(bytes).and_then(|()| file.sync_all())?;
    drop(file);
    std::fs::rename(&partial, path)?;
    path.parent().map_or(Ok(()), crate::sync_dir)
}

/// Writes a file at `path` whole, unless there's one, which it leaves. Whoever makes a key reads it back from there, so
/// processes that make one at once agree on the first.
pub fn write_unless_there(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let unique = format!("partial-{}-{}", std::process::id(), MADE.fetch_add(1, Ordering::Relaxed));
    let partial = path.with_extension(unique);
    let mut file = crate::file_options().write(true).create_new(true).open(&partial)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    // Unlike a rename, a link never replaces a file.
    let linked = written.and_then(|()| std::fs::hard_link(&partial, path));
    let _ = std::fs::remove_file(&partial);
    match linked {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        linked => linked.and_then(|()| path.parent().map_or(Ok(()), crate::sync_dir)),
    }
}
