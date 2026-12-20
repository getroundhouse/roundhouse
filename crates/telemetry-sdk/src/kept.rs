use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Some months of a hub's log, and short enough to read whole.
const LONGEST_BYTES: u64 = 10 * 1024 * 1024;

/// Moves the log at `path` aside once it's long, in place of the one moved aside before. A log that can't be moved is
/// left to grow, since a long log is better than none.
pub fn move_aside_if_long(path: &Path) {
    if std::fs::metadata(path).is_ok_and(|log| log.len() > LONGEST_BYTES) {
        let _ = std::fs::rename(path, moved_aside(path));
    }
}

pub(crate) fn moved_aside(path: &Path) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(".1");
    name.into()
}
