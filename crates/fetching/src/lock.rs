use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

/// An exclusive lock on the folder's `.lock` file for as long as this lives. Never remove that file, since a new
/// file at the same path would let a second holder in while the first still writes.
pub struct FolderLock {
    dir: PathBuf,
    file: File,
}

impl FolderLock {
    /// Taking it again while holding it waits forever.
    pub fn take(dir: &Path) -> io::Result<Self> {
        let file = lock_file(dir)?;
        file.lock()?;
        Ok(Self { dir: dir.to_path_buf(), file })
    }

    /// `None` while another holds it, rather than waiting for it to let go.
    pub fn try_take(dir: &Path) -> io::Result<Option<Self>> {
        let file = lock_file(dir)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { dir: dir.to_path_buf(), file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Drop for FolderLock {
    fn drop(&mut self) {
        // On Unix, closing our handle alone leaves the lock held while a child has a copy between fork and exec.
        let _ = self.file.unlock();
    }
}

fn lock_file(dir: &Path) -> io::Result<File> {
    std::fs::create_dir_all(dir)?;
    OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(".lock"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duplicate_handle_doesnt_keep_the_folder_locked_after_the_owner_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let lock = FolderLock::take(dir.path()).unwrap();
        // As a child holds between fork and exec, even for a file marked close-on-exec.
        let inherited = lock.file.try_clone().unwrap();
        assert!(FolderLock::try_take(dir.path()).unwrap().is_none());

        drop(lock);

        let next = FolderLock::try_take(dir.path()).unwrap().expect("the owner released the lock");
        drop(inherited);
        assert!(FolderLock::try_take(dir.path()).unwrap().is_none(), "the next owner holds it");
        drop(next);
    }
}
