use std::io;
use std::path::{Path, PathBuf};

use process::ProcessRecord;
use protocol::model::TerminalId;
use tracing::warn;

/// Dropped before [`ProcessRecords::finished`], as when the terminal's thread unwinds, they kill what they record,
/// since nothing else will end the shell or the job in front. Not the guard a call to an agent's CLI has, since what
/// they record changes while the terminal runs.
pub(in crate::terminals) struct ProcessRecords {
    shell: PathBuf,
    front: PathBuf,
    in_front: Option<u32>,
    finished: bool,
}

impl ProcessRecords {
    /// No terminal's ID has a `.`, so neither name can be another terminal's.
    pub(in crate::terminals) fn new(dir: &Path, terminal: &TerminalId) -> Self {
        let shell = dir.join(format!("terminal-{terminal}.pid"));
        Self { shell, front: dir.join(format!("terminal-{terminal}.front.pid")), in_front: None, finished: false }
    }

    pub(in crate::terminals) fn shell(&self, pid: u32) {
        write(&self.shell, pid);
    }

    /// The group of the job the shell runs in front, or `None` while the shell is in front itself.
    pub(in crate::terminals) fn front(&mut self, front: Option<u32>) {
        if front != self.in_front {
            self.in_front = front;
            match front {
                Some(group) => write(&self.front, group),
                None => remove(&self.front),
            }
        }
    }

    /// Deletes the records, so dropping them kills nothing. Called once the shell has ended, and, if the terminal was
    /// asked to end, the job in front too. A job that outlasts a shell that ended unasked was left running on purpose,
    /// so it isn't kept recorded.
    pub(in crate::terminals) fn finished(&mut self) {
        self.finished = true;
        remove(&self.shell);
        remove(&self.front);
    }
}

impl Drop for ProcessRecords {
    /// Kills a group only while the process at its record's PID still has the start time recorded.
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        for path in [&self.shell, &self.front] {
            if let Some(record) = ProcessRecord::read(path).filter(ProcessRecord::is_running) {
                process::signal_group(record.pid, process::Signal::Kill);
            }
            remove(path);
        }
    }
}

fn write(path: &Path, pid: u32) {
    if let Err(e) = ProcessRecord::write(path, pid) {
        warn!(
            name: "terminal.process_unrecorded",
            path = %path.display(),
            error = %e,
            "Couldn't record a process, so the provider can't stop it if the worker is killed"
        );
    }
}

fn remove(path: &Path) {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            warn!(
                name: "terminal.record_unremoved",
                path = %path.display(),
                error = %e,
                "Couldn't remove the record of a process"
            );
        }
        _ => {}
    }
}
