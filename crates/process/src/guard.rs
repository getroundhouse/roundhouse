use std::path::PathBuf;

use tracing::warn;

use crate::{ProcessRecord, Signal, signal_group};

/// A process group that dropping this ends, unless it's marked finished, with its leader's PID in a record while it
/// runs, so that what ends a killed worker's processes ends it too.
pub struct GroupGuard {
    leader: u32,
    record: Option<PathBuf>,
    finished: bool,
}

impl GroupGuard {
    /// `leader` has to have been started as a group leader, as [`own_group`](crate::own_group) starts it. Failing to
    /// write `record` is only logged, since it loses no more than the group's end if the worker is killed.
    pub fn new(leader: u32, record: Option<PathBuf>) -> Self {
        if let Some(path) = &record
            && let Err(error) = ProcessRecord::write(path, leader)
        {
            warn!(
                name: "process.unrecorded",
                pid = leader,
                path = %path.display(),
                %error,
                "Couldn't record a process, so it's left running if the worker is killed"
            );
        }
        Self { leader, record, finished: false }
    }

    /// The group has ended by itself, so only its record goes.
    pub fn finished(mut self) {
        self.finished = true;
    }
}

impl Drop for GroupGuard {
    fn drop(&mut self) {
        if !self.finished {
            signal_group(self.leader, Signal::Kill);
        }
        if let Some(path) = &self.record {
            let _ = std::fs::remove_file(path);
        }
    }
}
