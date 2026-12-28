use std::io::{self, Write as _};
use std::path::Path;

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
