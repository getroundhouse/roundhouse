#![cfg(test)]

use std::path::Path;

use serde_json::Value;

/// Every JSON log entry in `log` whose `event` field equals `event`.
pub(crate) fn log_events(log: &Path, event: &str) -> Vec<Value> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|entry| entry["event"] == event)
        .collect()
}

/// Waits for `log` to record a fresh `event` beyond `seen` and returns that single new entry.
pub(crate) fn next_log_event(log: &Path, event: &str, seen: usize) -> Value {
    let expected = seen + 1;
    let mut events = Vec::new();
    waiting::thread::wait(format!("{event} event #{expected}"), || {
        events = log_events(log, event);
        events.len() >= expected
    });
    assert_eq!(events.len(), expected, "unexpected extra {event} events: {events:?}");
    events.pop().unwrap()
}
