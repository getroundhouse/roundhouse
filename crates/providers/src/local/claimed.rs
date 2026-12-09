use std::path::Path;

use protocol::paths::WORKER_LOCK_FILE;

use crate::WorkerLiveness;

/// The system lets go of the claim when its holder dies, however it dies, so it's the one thing that says a worker has
/// gone. It never creates the lock file, since a worker that is starting would then find it already there, and
/// `worker::claim_instance` retries for longer than the shared lock is held.
///
/// No lock file is `Unknown`, not `Gone`, since a worker may be about to take the claim.
pub(super) fn claim_liveness(dir: &Path) -> WorkerLiveness {
    let Ok(lock) = std::fs::File::open(dir.join(WORKER_LOCK_FILE)) else {
        return WorkerLiveness::Unknown;
    };
    match lock.try_lock_shared() {
        Ok(()) => WorkerLiveness::Gone,
        Err(std::fs::TryLockError::WouldBlock) => WorkerLiveness::Running,
        Err(std::fs::TryLockError::Error(_)) => WorkerLiveness::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use protocol::model::InstanceId;

    use super::*;
    use crate::Provider as _;
    use crate::local::{LocalConfig, LocalProvider};

    fn provider(dir: &Path) -> LocalProvider {
        LocalProvider::new(LocalConfig {
            worker_exe: "/bin/roundhoused".into(),
            instances_dir: dir.join("instances"),
            workspaces_root: dir.join("workspaces"),
            clones_dir: dir.join("clones"),
            worker_logs_dir: dir.join("worker-logs"),
            environment: process::Environment::NONE,
            dials: false,
            hub_address_file: None,
        })
    }

    fn hold_claim(dir: &Path) -> std::fs::File {
        std::fs::create_dir_all(dir).unwrap();
        let claim = std::fs::File::create(dir.join(WORKER_LOCK_FILE)).unwrap();
        claim.try_lock().unwrap();
        claim
    }

    #[tokio::test]
    async fn a_worker_holding_its_claim_is_running_and_one_that_let_go_of_it_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let provider = provider(dir.path());
        let id: InstanceId = "a".into();
        provider.create(&id, None, None).await.unwrap();
        let claim = hold_claim(&dir.path().join("instances/a"));

        let held = provider.worker_state(&id).await.unwrap();
        // A process another test is starting holds a copy of every open file until it has started, so a claim let go a
        // moment ago can still read as held.
        drop(claim);
        let instance = dir.path().join("instances/a");
        waiting::task::until(Duration::from_secs(5), "the claim to be let go", || {
            claim_liveness(&instance) == WorkerLiveness::Gone
        })
        .await;
        let let_go = provider.worker_state(&id).await.unwrap();

        assert_eq!((held, let_go), (WorkerLiveness::Running, WorkerLiveness::Gone));
    }

    #[tokio::test]
    async fn an_instance_nobody_has_claimed_is_unknown_and_stays_unclaimed() {
        let dir = tempfile::tempdir().unwrap();
        let provider = provider(dir.path());
        let id: InstanceId = "a".into();
        provider.create(&id, None, None).await.unwrap();
        let missing: InstanceId = "b".into();

        let unclaimed = provider.worker_state(&id).await.unwrap();
        let not_there = provider.worker_state(&missing).await.unwrap();

        assert_eq!((unclaimed, not_there), (WorkerLiveness::Unknown, WorkerLiveness::Unknown));
        assert!(!dir.path().join("instances/a").join(WORKER_LOCK_FILE).exists(), "asking made the claim's file");
    }
}
