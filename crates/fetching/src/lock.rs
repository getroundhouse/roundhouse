use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// An exclusive lock on the `.lock` file in a folder, for as long as this lives. The lock goes with the process, so a
/// crash leaves none behind. The `.lock` file is never removed, since a new one would be a new file to lock, and let a
/// second holder in while the first still writes.
pub struct FolderLock {
    dir: PathBuf,
    _file: File,
}

impl FolderLock {
    /// Taking it again while holding it waits forever.
    pub fn take(dir: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(".lock"))?;
        file.lock()?;
        Ok(Self { dir: dir.to_path_buf(), _file: file })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}
