use std::time::Duration;

use gpui_kit::AppContext as _;

use super::{TIMEOUT, TestDaemon, Ui, sidebar_loaded};

/// A process stopped, as a hub that doesn't answer, until this goes, or until it's killed.
pub(crate) struct Frozen {
    pid: String,
    killed: bool,
}

impl Frozen {
    /// Linux hands `SIGSTOP` to one thread, and stops the rest only once that one runs, so on a busy machine another
    /// can still answer after `kill` has returned.
    pub(crate) fn stop(pid: u32) -> Self {
        let frozen = Self { pid: pid.to_string(), killed: false };
        frozen.signal("-STOP");
        waiting::thread::until(TIMEOUT, format!("process {} never stopped", frozen.pid), || stopped(&frozen.pid));
        frozen
    }

    /// Ends it without its going on first, as a hub that crashed while it was asked something.
    pub(crate) fn kill(mut self) {
        self.signal("-KILL");
        self.killed = true;
    }

    fn signal(&self, signal: &str) {
        let sent = std::process::Command::new("kill").args([signal, &self.pid]).status().unwrap();
        assert!(sent.success(), "kill {signal} {}", self.pid);
    }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        if !self.killed {
            self.signal("-CONT");
        }
    }
}

/// A thread's state follows its name, which is in parentheses and can hold anything, so it's read from after the last
/// of them.
#[cfg(target_os = "linux")]
fn stopped(pid: &str) -> bool {
    let Ok(threads) = std::fs::read_dir(format!("/proc/{pid}/task")) else { return false };
    threads.flatten().all(|thread| {
        let stat = std::fs::read_to_string(thread.path().join("stat")).unwrap_or_default();
        stat.rsplit_once(") ").is_some_and(|(_, after)| after.starts_with(['T', 't', 'Z', 'X']))
    })
}

/// Whether the process `pid` has stopped. On a Mac `ps` says so once all of it has.
#[cfg(not(target_os = "linux"))]
fn stopped(pid: &str) -> bool {
    let shown = std::process::Command::new("ps").args(["-o", "stat=", "-p", pid]).output().unwrap();
    String::from_utf8_lossy(&shown.stdout).trim_start().starts_with('T')
}

/// The hub can't answer however long it's given, so this only has to be long enough to be a wait.
const GIVE_UP_AFTER: Duration = Duration::from_millis(250);

impl Ui<'_> {
    /// Stops the hub's process once the workspace on screen has read what it reads by itself.
    pub(crate) fn freeze_hub(&mut self, daemon: &TestDaemon) -> Frozen {
        self.wait_for_the_sidebar_of_changes();
        Frozen::stop(daemon.client().hub_status().unwrap().pid)
    }

    /// In a test the app's reads run on the test's own thread, so a list asked of a hub held still would wait for good,
    /// and the test with it.
    pub(crate) fn wait_for_the_sidebar_of_changes(&mut self) {
        self.wait("the sidebar of changes to show what it starts on", |ui| {
            let Some(pane) = ui.pane() else { return true };
            ui.cx.read_entity(&pane, |pane, cx| !pane.changes_open(cx) || sidebar_loaded(pane, cx))
        });
    }

    pub(crate) fn give_up_on_a_frozen_hub_soon(&mut self) {
        self.cx.update(|cx| cx.set_global(desktop::Timers { keeping: GIVE_UP_AFTER, ..desktop::Timers::DEFAULT }));
    }
}
