//! One instance has one worker, since a provider's `connect` can be asked again.

use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use process::ProcessRecord;
use protocol::paths::{WORKER_LOCK_FILE, WORKER_RECORD_FILE};

/// How long a worker that finds the claim held looks again before it takes the claim to be another worker's, since the
/// local provider's `worker_state` holds the same lock shared for a moment to see whether anyone holds it.
const LOOK_AGAIN_FOR: Duration = Duration::from_millis(500);

/// The lock goes with the process.
#[derive(Debug)]
pub struct InstanceClaim {
    _lock: File,
}

#[derive(Debug, thiserror::Error)]
pub enum ClaimError {
    #[error("another worker is serving the instance in {0}")]
    Taken(PathBuf),
    #[error("{what}")]
    Io { what: String, source: io::Error },
}

pub fn claim_instance(state_dir: &Path) -> Result<InstanceClaim, ClaimError> {
    claim_instance_with(state_dir, || {})
}

fn claim_instance_with(state_dir: &Path, on_would_block: impl FnMut()) -> Result<InstanceClaim, ClaimError> {
    let io = |what: String| move |source| ClaimError::Io { what, source };
    std::fs::create_dir_all(state_dir).map_err(io(format!("creating {}", state_dir.display())))?;
    let path = state_dir.join(WORKER_LOCK_FILE);
    let lock = File::create(&path).map_err(io(format!("opening {}", path.display())))?;
    match lock_unless_held(&lock, on_would_block) {
        Ok(true) => {}
        Ok(false) => return Err(ClaimError::Taken(state_dir.to_path_buf())),
        Err(e) => return Err(io(format!("locking {}", path.display()))(e)),
    }
    let record = state_dir.join(WORKER_RECORD_FILE);
    ProcessRecord::write(&record, std::process::id()).map_err(io(format!("writing {}", record.display())))?;
    Ok(InstanceClaim { _lock: lock })
}

#[expect(
    clippy::disallowed_methods,
    reason = "the pace a claim that's held is looked at again, in case what holds it is only the provider's look"
)]
fn lock_unless_held(lock: &File, mut on_would_block: impl FnMut()) -> io::Result<bool> {
    let deadline = Instant::now() + LOOK_AGAIN_FOR;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(true),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                on_would_block();
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(TryLockError::WouldBlock) => return Ok(false),
            Err(TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// Claims the instance for a worker that outlives its hub. `None` if another worker has it, which this leaves it to.
pub fn claim_to_serve(state_dir: &Path) -> Result<Option<InstanceClaim>, ClaimError> {
    match claim_instance(state_dir) {
        Err(ClaimError::Taken(_)) => Ok(None),
        claimed => claimed.map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lock goes with the open file, and a process another thread is starting holds a copy of every open file until
    /// it has started, so while other tests start processes a claim let go a moment ago can still read as taken.
    fn claim_once_let_go(state_dir: &Path) -> Result<InstanceClaim, ClaimError> {
        let mut claimed = None;
        waiting::thread::up_to(waiting::LIMIT, || {
            let tried = claim_instance(state_dir);
            let taken = matches!(tried, Err(ClaimError::Taken(_)));
            claimed = Some(tried);
            !taken
        });
        claimed.expect("a wait looks at least once")
    }

    #[test]
    fn an_instance_has_one_worker_at_a_time() {
        let dir = tempfile::tempdir().unwrap();

        let first = claim_instance(dir.path()).unwrap();
        let second = claim_instance(dir.path());
        drop(first);
        let after = claim_once_let_go(dir.path());

        assert!(matches!(second, Err(ClaimError::Taken(_))), "{second:?}");
        assert!(after.is_ok(), "{after:?}");
        let record = ProcessRecord::read(&dir.path().join(WORKER_RECORD_FILE)).unwrap();
        assert_eq!(record.pid, std::process::id());
        assert!(record.is_running());
    }

    /// The lock is held shared for a moment, as the local provider's look does as a worker starts. A process another
    /// thread is starting can hold it a little longer, so the claim may look more than once.
    #[test]
    fn a_look_at_the_claim_doesnt_stop_a_worker_taking_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(WORKER_LOCK_FILE), "").unwrap();
        let looked = File::open(dir.path().join(WORKER_LOCK_FILE)).unwrap();
        looked.try_lock_shared().unwrap();
        let mut looked = Some(looked);
        let mut retries = 0usize;

        let claimed = claim_instance_with(dir.path(), || {
            retries += 1;
            looked.take();
        });

        assert!(claimed.is_ok(), "{claimed:?}");
        assert!(retries >= 1, "should retry after encountering the shared lock");
    }

    #[test]
    fn a_worker_leaves_an_instance_to_another_that_has_it() {
        let dir = tempfile::tempdir().unwrap();
        let _other = claim_instance(dir.path()).unwrap();

        let claimed = claim_to_serve(dir.path());

        assert!(matches!(claimed, Ok(None)), "{claimed:?}");
    }
}
