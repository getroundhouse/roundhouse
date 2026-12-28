use std::fs::File;
use std::io;
use std::path::Path;

/// Syncs `dir`, except on Windows, where a directory can't be opened as a file, so this would fail.
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    if cfg!(windows) {
        return Ok(());
    }
    File::open(dir).and_then(|handle| handle.sync_all())
}
