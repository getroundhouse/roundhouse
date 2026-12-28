#![cfg(test)]

use std::path::Path;

use serde_json::Value;

use super::TestDaemon;

/// Every JSON log entry in `log` whose `event` field equals `event`.
pub(crate) fn log_events(log: &Path, event: &str) -> Vec<Value> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|entry| entry["event"] == event)
        .collect()
}

/// How many times the daemon's hub has logged `event`.
#[cfg(unix)]
pub(crate) fn hub_logged(daemon: &TestDaemon, event: &str) -> usize {
    log_events(&daemon.hub_log(), event).len()
}

/// How many times the daemon's workers have logged `event`.
#[cfg(unix)]
pub(crate) fn worker_logged(daemon: &TestDaemon, event: &str) -> usize {
    let logs = std::fs::read_dir(daemon.paths().worker_logs_dir).into_iter().flatten().flatten();
    logs.map(|log| log_events(&log.path(), event).len()).sum()
}
