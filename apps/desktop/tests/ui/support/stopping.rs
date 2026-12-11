#![cfg(test)]

use std::process::Child;

use super::{TIMEOUT, TestDaemon};

impl Drop for TestDaemon {
    /// Waits for each to exit, so none is running in its directory as that's removed. A hub that's gone already, such
    /// as one of another build that a test killed, is what was wanted.
    fn drop(&mut self) {
        let started = self.started.close();
        let stopped = local_hub::stop_hub(&self.hub.paths);
        let outlived: Vec<u32> = started.into_iter().filter_map(|mut hub| stop(&mut hub)).collect();
        // Not in a test that failed, since a panic as it unwinds would end the run without saying why.
        if std::thread::panicking() {
            return;
        }
        assert!(stopped.is_ok(), "the hub didn't stop: {stopped:?}");
        assert!(
            outlived.is_empty(),
            "hubs the test started were still running after it, and were killed: {outlived:?}"
        );
    }
}

/// Stops `hub` with a signal, and kills it if it doesn't exit in time, since it can have started as the last one
/// stopped, before it listened. Returns its pid if it was killed.
pub(super) fn stop(hub: &mut Child) -> Option<u32> {
    let running = |hub: &mut Child| matches!(hub.try_wait(), Ok(None));
    if running(hub) {
        process::signal_group(hub.id(), process::Signal::Terminate);
    }
    if waiting::thread::up_to(TIMEOUT, || !running(hub)) {
        return None;
    }
    let _ = hub.kill();
    let _ = hub.wait();
    Some(hub.id())
}
