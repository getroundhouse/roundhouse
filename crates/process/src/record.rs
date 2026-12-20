use std::io;
use std::path::Path;

/// `None` if it isn't running. It doesn't change when the clock is set, and only compares with one from the same
/// machine.
pub fn start_time(pid: u32) -> Option<String> {
    crate::sys::start_time(pid)
}

/// A PID with its start time, since the PID alone could have been reused by the time the record is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessRecord {
    pub pid: u32,
    pub started: String,
}

impl ProcessRecord {
    /// Capture at launch, before the child can be reaped. An unavailable start time
    /// leaves the PID usable for supervision but never matches a usage reading.
    pub fn capture(pid: u32) -> Self {
        Self { pid, started: start_time(pid).unwrap_or_default() }
    }

    pub fn write(path: &Path, pid: u32) -> io::Result<()> {
        Self::capture(pid).save(path)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, format!("{}\n{}\n", self.pid, self.started))
    }

    /// `None` also for a record without a start time, which can't prove which process it means.
    pub fn read(path: &Path) -> Option<Self> {
        let contents = std::fs::read_to_string(path).ok()?;
        let mut lines = contents.lines();
        let pid = lines.next()?.parse().ok()?;
        let started = lines.next().filter(|line| !line.is_empty())?.to_string();
        Some(Self { pid, started })
    }

    pub fn is_running(&self) -> bool {
        crate::sys::started_at(self.pid, &self.started)
    }

    /// Whether the record's process group is still running. Call it only after [`ProcessRecord::is_running`] has shown
    /// the record is still that process's. On Windows, where a stop ends the whole group at once, it's only the leader.
    pub fn group_running(&self) -> bool {
        #[cfg(unix)]
        return crate::group_running(self.pid);
        #[cfg(windows)]
        return self.is_running();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_identifies_a_running_process() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agents/one");

        ProcessRecord::write(&path, std::process::id()).unwrap();

        let record = ProcessRecord::read(&path).unwrap();
        assert_eq!(record.pid, std::process::id());
        assert!(record.is_running());
    }

    #[test]
    fn a_reused_pid_is_not_the_recorded_process() {
        let record = ProcessRecord { pid: std::process::id(), started: "long ago".to_string() };

        assert!(!record.is_running());
    }

    #[test]
    fn a_record_without_a_start_time_is_not_usable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent");

        std::fs::write(&path, "123\n\n").unwrap();
        assert_eq!(ProcessRecord::read(&path), None);

        std::fs::write(&path, "not a pid\nsomeday\n").unwrap();
        assert_eq!(ProcessRecord::read(&path), None);

        assert_eq!(ProcessRecord::read(&dir.path().join("missing")), None);
    }
}
