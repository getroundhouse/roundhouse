use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::process::Child;
#[cfg(unix)]
use std::process::Command;

use process::ProcessRecord;
use protocol::model::Workspace;
use protocol::paths::{AGENTS_DIR, Paths};

use super::TestDaemon;

/// Returns what `kill` did. Signal 0 only checks that the process exists.
#[cfg(unix)]
pub(crate) fn signal(pid: u32, signal: i32) -> i32 {
    // SAFETY: `kill` takes any PID and signal, and touches no memory of ours.
    unsafe { libc::kill(i32::try_from(pid).unwrap(), signal) }
}

#[cfg(unix)]
pub(crate) fn terminate(pid: u32) {
    signal(pid, libc::SIGTERM);
}

pub(crate) use process::testing::is_running as is_alive;

/// A test daemon's hubs and workers, and what starts a worker, are all given paths in its folder.
#[cfg(unix)]
fn running_from(folder: &Path) -> String {
    let listed = Command::new("ps").args(["-axo", "pid=,ppid=,etime=,command="]).output();
    let listed = listed.map_or_default(|ps| String::from_utf8_lossy(&ps.stdout).into_owned());
    let folder = folder.to_string_lossy();
    listed.lines().filter(|line| line.contains(folder.as_ref())).collect::<Vec<_>>().join("\n")
}

/// Windows gives a process's program without its command, so this lists only what runs from a program in `folder`.
#[cfg(windows)]
fn running_from(folder: &Path) -> String {
    let running = process::running_in(folder);
    running.iter().map(|it| format!("{} {}", it.pid, it.program.display())).collect::<Vec<_>>().join("\n")
}

#[cfg(unix)]
pub(crate) fn parent_of(pid: u32) -> u32 {
    let out = Command::new("ps").args(["-o", "ppid=", "-p", &pid.to_string()]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
}

#[cfg(unix)]
/// Returns the pid from the look that found it, rather than a second, which can find nothing just after the first
/// found it.
pub(crate) fn wait_for_pid(what: &str, pattern: &str) -> u32 {
    let mut found = None;
    super::wait_until(what, || {
        let out = Command::new("pgrep").args(["-f", pattern]).output().unwrap();
        found = String::from_utf8_lossy(&out.stdout).split_whitespace().next().and_then(|p| p.parse().ok());
        found.is_some()
    });
    found.unwrap()
}

#[cfg(unix)]
/// Unique to this run, since another checkout's tests can be running at once.
pub(crate) fn a_sleep_unique_to_this_run() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    format!("sleep {}.{:09}", 7000 + std::process::id() % 1000, now.subsec_nanos())
}

#[cfg(unix)]
fn ask_to_stop(hub: &Hub, _runtime: &tokio::runtime::Handle, _paths: &Paths) {
    terminate(hub.id());
}

/// Windows sends Ctrl-Break, its nearest to SIGTERM, only to a process on the sender's own console.
#[cfg(windows)]
fn ask_to_stop(_hub: &Hub, runtime: &tokio::runtime::Handle, paths: &Paths) {
    let _ = local_hub::stop_hub(runtime, paths);
}

/// Dropped while it's still running, it's killed and waited for, so it's never left behind.
pub(crate) struct Hub(Child);

impl From<Child> for Hub {
    fn from(child: Child) -> Self {
        Self(child)
    }
}

impl Deref for Hub {
    type Target = Child;

    fn deref(&self) -> &Child {
        &self.0
    }
}

impl DerefMut for Hub {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

impl TestDaemon {
    /// Waits for one to be left, since a worker started only to read something may still be ending.
    pub(crate) fn worker_pid(&self) -> u32 {
        let mut running = Vec::new();
        super::wait_until("one worker to be running", || {
            running = self.running_workers();
            running.len() == 1
        });
        running[0]
    }

    /// Read from the record a worker makes once it holds its instance, so it needs neither `ps` nor a Unix.
    fn running_workers(&self) -> Vec<u32> {
        let providers = std::fs::read_dir(self.path("provider-instances")).into_iter().flatten();
        let local = std::fs::read_dir(self.paths().instances_dir).into_iter().flatten();
        local
            .chain(providers)
            .flatten()
            .filter_map(|instance| {
                process::ProcessRecord::read(&instance.path().join(protocol::paths::WORKER_RECORD_FILE))
            })
            .filter(process::ProcessRecord::is_running)
            .map(|worker| worker.pid)
            .collect()
    }

    /// Prints the workers' logs and the recording provider's, since a worker that couldn't answer its hub may only say
    /// why there.
    fn print_worker_logs(&self) {
        const KEPT: usize = 2000;
        let dirs = [self.paths().worker_logs_dir, self.path("provider-instances")];
        let logs = dirs.iter().flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten()).flatten();
        for log in logs.filter(|log| log.path().extension().is_some_and(|extension| extension == "log")) {
            let Ok(written) = std::fs::read(log.path()) else { continue };
            let end = String::from_utf8_lossy(&written[written.len().saturating_sub(KEPT)..]).into_owned();
            eprintln!("what the worker of instance {} logged, at the end:\n{end}", log.file_name().to_string_lossy());
        }
    }

    fn print_what_runs(&self) {
        for instance in std::fs::read_dir(self.paths().instances_dir).into_iter().flatten().flatten() {
            let record = process::ProcessRecord::read(&instance.path().join(protocol::paths::WORKER_RECORD_FILE));
            let worker = record.map(|worker| (worker.pid, worker.is_running()));
            let instance = instance.file_name();
            eprintln!("the worker instance {} recorded, and whether it runs: {worker:?}", instance.to_string_lossy());
        }
        eprintln!("what runs from the test daemon's folder:\n{}", running_from(self.dir.path()));
    }

    /// The processes the provider can stop if the worker dies. It removes the records as it takes them up.
    pub(crate) fn recorded_processes(&self, workspace: &Workspace) -> Vec<ProcessRecord> {
        let instance = self.paths().instances_dir.join(workspace.instance_id.as_str());
        let records = std::fs::read_dir(instance.join(AGENTS_DIR)).into_iter().flatten().flatten();
        records.filter_map(|record| ProcessRecord::read(&record.path())).collect()
    }

    pub(crate) fn kill_worker(pid: u32) {
        process::signal_group(pid, process::Signal::Kill);
    }

    /// Leaves its workers running for the next hub, as a hub that crashes does.
    pub(crate) fn kill_hub(&mut self) {
        let mut hub = self.hub.take().unwrap();
        hub.kill().unwrap();
        hub.wait().unwrap();
    }

    pub(crate) fn restart_hub(&mut self) {
        self.kill_hub();
        self.start_hub();
    }

    pub(crate) fn kill_hub_and_workers(&mut self) {
        self.kill_hub();
        self.kill_what_hubs_left_running();
    }

    /// Kills it, as dropping it does, if it takes too long to exit.
    pub(crate) fn stop_hub(&mut self) {
        let Some(mut hub) = self.hub.take() else { return };
        ask_to_stop(&hub, self.runtime.handle(), &self.paths());
        waiting::thread::up_to(waiting::LIMIT, || !matches!(hub.try_wait(), Ok(None)));
    }

    fn kill_what_hubs_left_running(&self) {
        let providers = std::fs::read_dir(self.path("provider-instances")).into_iter().flatten();
        let local = std::fs::read_dir(self.paths().instances_dir).into_iter().flatten();
        for instance in local.chain(providers).flatten() {
            let agents = std::fs::read_dir(instance.path().join("agents")).into_iter().flatten().flatten();
            let worker = instance.path().join(protocol::paths::WORKER_RECORD_FILE);
            for record in std::iter::once(worker).chain(agents.map(|agent| agent.path())) {
                if let Some(running) = process::ProcessRecord::read(&record).filter(process::ProcessRecord::is_running)
                {
                    process::signal_group(running.pid, process::Signal::Kill);
                }
            }
        }
    }
}

impl Drop for TestDaemon {
    fn drop(&mut self) {
        // Nothing of a test daemon outlasts its test but what the test printed.
        if std::thread::panicking() {
            let logged = std::fs::read(self.hub_log()).unwrap_or_default();
            eprintln!("what the test daemon's hubs logged:\n{}", String::from_utf8_lossy(&logged));
            self.print_worker_logs();
            self.print_what_runs();
        }
        self.stop_hub();
        // A hub that was killed left its workers running for the next hub, and there's no next one.
        self.kill_what_hubs_left_running();
    }
}
