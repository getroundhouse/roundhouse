use std::fs::{File, OpenOptions, TryLockError};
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
        let file = lock_file(dir)?;
        file.lock()?;
        Ok(Self { dir: dir.to_path_buf(), _file: file })
    }

    /// `None` while another holds it, rather than waiting for it to let go.
    pub fn try_take(dir: &Path) -> io::Result<Option<Self>> {
        let file = lock_file(dir)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { dir: dir.to_path_buf(), _file: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

fn lock_file(dir: &Path) -> io::Result<File> {
    std::fs::create_dir_all(dir)?;
    OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(".lock"))
}
