use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

use super::super::path_from_git;
use super::reading::{Read, read};

/// A file modified this recently is read again at each look, since a write in the same tick of the filesystem's clock,
/// two seconds on FAT, leaves its time as it was.
const UNSETTLED: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Seen(HashMap<Vec<u8>, Looked>);

struct Looked {
    size: u64,
    modified: SystemTime,
    settled: bool,
    read: Read,
}

impl Seen {
    /// Reads the file again only if its size or modified time has changed, or was too recent to say. What it read goes
    /// in `seen_now` for the next look. `None` where there's no file or link, or one the worker can't read.
    pub(super) fn look(&self, seen_now: &mut Self, worktree: &Path, path: &[u8], at: SystemTime) -> Option<Read> {
        let full = worktree.join(path_from_git(path));
        // Unfollowed, since a link git tracks is the link and not what it names.
        let meta = std::fs::symlink_metadata(&full).ok()?;
        let (size, modified) = (meta.len(), meta.modified().ok()?);
        let kept = self.0.get(path).filter(|was| was.settled && was.size == size && was.modified == modified);
        let read = match kept {
            Some(was) => was.read.clone(),
            None => read(&full, &meta).ok()??,
        };
        let settled = at.duration_since(modified).is_ok_and(|age| age > UNSETTLED);
        seen_now.0.insert(path.to_vec(), Looked { size, modified, settled, read: read.clone() });
        Some(read)
    }
}
