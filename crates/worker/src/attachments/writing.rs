use std::io;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use protocol::client::{ApiError, ErrorCode};

use crate::context_dir::Folder;

const MAX_SAME_NAME: u32 = 1000;

/// Gives each write a separate partial file.
static WRITES: AtomicU64 = AtomicU64::new(0);

/// A file there with that name and these bytes is this file, so writing it again finds it. One with other bytes keeps
/// its name, and this one is numbered, as `build (2).log`.
pub fn write(worktree: &Path, name: &str, data: &[u8]) -> Result<PathBuf, ApiError> {
    let name = protocol::attachment::file_name(name);
    let failed = |e: io::Error| ApiError::new(ErrorCode::Worker, format!("couldn't put {name} in the worktree: {e}"));
    let dir = Folder::Attachments.make(worktree).map_err(failed)?;
    // Linked into place once written whole, so the file is never half written under its name.
    let partial = dir.join(format!(".partial-{}-{}", std::process::id(), WRITES.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&partial, data).map_err(failed)?;
    let placed = place(&dir, &name, &partial, data);
    let _ = std::fs::remove_file(&partial);
    placed.map_err(failed)
}

/// Only ever adds a name, so it can't replace a file another prompt put there meanwhile.
fn place(dir: &Path, name: &str, partial: &Path, data: &[u8]) -> io::Result<PathBuf> {
    for n in 1..=MAX_SAME_NAME {
        let target = dir.join(numbered(name, n));
        match std::fs::hard_link(partial, &target) {
            Ok(()) => return Ok(target),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if holds(&target, data)? {
                    return Ok(target);
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other(format!("there are already {MAX_SAME_NAME} different files called {name}")))
}

pub(super) fn numbered(name: &str, n: u32) -> String {
    if n == 1 {
        return name.to_string();
    }
    let path = Path::new(name);
    match (path.file_stem().and_then(|s| s.to_str()), path.extension().and_then(|s| s.to_str())) {
        (Some(stem), Some(extension)) => format!("{stem} ({n}).{extension}"),
        _ => format!("{name} ({n})"),
    }
}

fn holds(path: &Path, data: &[u8]) -> io::Result<bool> {
    let metadata = std::fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() != u64::try_from(data.len()).unwrap_or(u64::MAX) {
        return Ok(false);
    }
    let mut there = Vec::with_capacity(data.len());
    std::fs::File::open(path)?.read_to_end(&mut there)?;
    Ok(there == data)
}
