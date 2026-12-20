use std::fs::{File, TryLockError};
use std::io;
use std::path::Path;

#[must_use = "the file is only marked for as long as this is kept"]
pub struct RunningFrom {
    _marked: File,
}

impl RunningFrom {
    pub fn mark(program: &Path) -> io::Result<Self> {
        let file = File::open(program)?;
        file.try_lock_shared().map_err(io::Error::from)?;
        Ok(Self { _marked: file })
    }
}

#[must_use = "the file is only claimed for as long as this is kept"]
pub struct Claimed {
    _claimed: File,
}

/// `None` while a process has it marked as the one it runs from.
pub fn claim_unused(path: &Path) -> io::Result<Option<Claimed>> {
    let file = File::open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(Claimed { _claimed: file })),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_marked_file_cannot_be_claimed_until_the_mark_goes() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let marked = RunningFrom::mark(file.path()).unwrap();

        let while_marked = claim_unused(file.path()).unwrap();
        drop(marked);
        let after = claimed_once_free(file.path());

        assert!(while_marked.is_none());
        assert!(after.is_some());
    }

    /// A child that another test is starting holds this process's open files, and so the mark, until it runs its
    /// program.
    fn claimed_once_free(path: &Path) -> Option<Claimed> {
        let mut claimed = None;
        waiting::thread::up_to(Duration::from_secs(10), || {
            claimed = claim_unused(path).unwrap();
            claimed.is_some()
        });
        claimed
    }

    #[test]
    fn a_claimed_file_cannot_be_marked() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let _claimed = claim_unused(file.path()).unwrap().unwrap();

        assert!(RunningFrom::mark(file.path()).is_err());
    }

    #[test]
    fn a_file_can_be_marked_more_than_once() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let _first = RunningFrom::mark(file.path()).unwrap();

        assert!(RunningFrom::mark(file.path()).is_ok());
    }
}
