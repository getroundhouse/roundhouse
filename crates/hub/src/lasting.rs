use std::fs::File;
use std::io;
use std::path::Path;

/// Syncs `dir`, except on Windows, where a directory can't be opened as a file, so this would fail.
pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    if cfg!(windows) {
        return Ok(());
    }
    File::open(dir).and_then(|handle| handle.sync_all())
}

/// Makes `dir` as [`private_files::create_dir_all`] does, so only this user can open it, and syncs its parent. Does
/// nothing if it's there already.
pub(crate) fn create_dir_all(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    private_files::create_dir_all(dir)?;
    dir.parent().map_or(Ok(()), sync_dir)
}
