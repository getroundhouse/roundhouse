use std::io;
use std::path::Path;

pub(crate) use private_files::sync_dir;

/// Makes `dir` as [`private_files::create_dir_all`] does, so only this user can open it, and syncs its parent. Does
/// nothing if it's there already.
pub(crate) fn create_dir_all(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    private_files::create_dir_all(dir)?;
    dir.parent().map_or(Ok(()), sync_dir)
}
