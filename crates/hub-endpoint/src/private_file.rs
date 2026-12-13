use std::io::Write as _;
use std::path::Path;

/// A reader sees the old file or the new one, never part of one. On Windows too, since Rust opens a file to read
/// sharing its deletion, so a reader holding it open doesn't stop the rename.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let partial = path.with_extension("partial");
    let mut file = private_files::file_options().write(true).create(true).truncate(true).open(&partial)?;
    file.write_all(bytes).and_then(|()| file.sync_all())?;
    drop(file);
    std::fs::rename(&partial, path)
}
