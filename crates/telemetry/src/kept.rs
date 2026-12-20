use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Some months of a hub's log, and short enough to read whole.
const LONGEST_BYTES: u64 = 10 * 1024 * 1024;

/// Moves the log at `path` aside once it's long, in place of the one moved aside before. A log that can't be moved is
/// left to grow, since a long log is better than none.
pub fn move_aside_if_long(path: &Path) {
    let _ = make_room(path, 0);
}

/// A telemetry writer can skip a batch if rotating failed. A log keeps writing either way.
pub(crate) fn make_room(path: &Path, bytes: u64) -> std::io::Result<()> {
    let Some(limit) = LONGEST_BYTES.checked_sub(bytes) else {
        return Err(std::io::ErrorKind::FileTooLarge.into());
    };
    match std::fs::metadata(path) {
        Ok(log) if log.len() > limit => std::fs::rename(path, moved_aside(path)),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(crate) fn moved_aside(path: &Path) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(".1");
    name.into()
}
