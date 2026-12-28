//! The job a shell runs in front, which is in a separate process group and can outlast the shell.

#[cfg(unix)]
use std::time::Duration;

use portable_pty::MasterPty;
#[cfg(unix)]
use tokio::time::Instant;

/// Often enough that a stop takes barely longer than the job does to end, since asking is one system call.
#[cfg(unix)]
const STILL_RUNNING_EVERY: Duration = Duration::from_millis(20);

/// The group of the job the shell runs in front, if it isn't the shell's own group.
#[derive(Clone, Copy)]
pub(super) enum Front {
    Looked(Option<u32>),
    /// The group in front as it was when the shell was hung up on, which is the job a stop ends. Nothing looks again
    /// after, since what the shell runs in front as it exits, such as its exit trap's commands, isn't that job.
    HungUpOn(Option<u32>),
}

impl Front {
    pub(super) fn group(self) -> Option<u32> {
        match self {
            Front::Looked(group) | Front::HungUpOn(group) => group,
        }
    }
}

/// The group in front, which a PTY says only while its shell runs.
#[cfg(unix)]
pub(super) fn in_front(master: &dyn MasterPty) -> Option<u32> {
    master.process_group_leader().and_then(|group| u32::try_from(group).ok())
}

#[cfg(windows)]
pub(super) fn in_front(_master: &dyn MasterPty) -> Option<u32> {
    None
}

/// Returns once the job has gone, killing it from `kill_at` on.
#[cfg(unix)]
#[expect(
    clippy::disallowed_methods,
    reason = "the pace a job that outlasted its shell is looked at again until it ends or its grace is up"
)]
pub(super) async fn outlasted_by(front: Front, kill_at: Instant) {
    let Some(group) = front.group() else { return };
    while process::group_running(group) {
        if Instant::now() >= kill_at {
            process::signal_group(group, process::Signal::Kill);
        }
        tokio::time::sleep(STILL_RUNNING_EVERY).await;
    }
}
