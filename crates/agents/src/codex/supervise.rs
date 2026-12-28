use std::sync::Arc;

use tokio::process::{ChildStderr, ChildStdout};
use tokio::sync::mpsc;
use tracing::Instrument as _;

use super::notifications;
use super::running::Shared;
use crate::stdio;

pub(super) async fn supervise(
    child: process::GroupChild,
    stdout: ChildStdout,
    stderr: ChildStderr,
    shared: Arc<Shared>,
) {
    let watching = tokio::spawn(watch(child, stdout, stderr, shared.clone()).in_current_span());
    shared.run.watched_by(watching).await;
}

/// Whether Codex was seen to exit. If not, it may still be at work, so nothing it was doing is settled.
async fn watch(mut child: process::GroupChild, stdout: ChildStdout, stderr: ChildStderr, shared: Arc<Shared>) -> bool {
    let (tx, rx) = mpsc::channel(256);
    let out = tokio::spawn(stdio::read_json_lines(stdout, shared.tap.clone(), tx).in_current_span());
    let events = tokio::spawn(notifications::read(shared.clone(), rx).in_current_span());
    let err = tokio::spawn(stdio::read_stderr(stderr).in_current_span());
    let status = child.wait().await;
    shared.run.reaped();
    let ended = crate::run::ended(status, child);
    shared.run.mark_gone();
    shared.rpc.close().await;
    let stderr_tail = stdio::drain_with_events(out, events, err, shared.drain_grace).await;
    {
        let mut state = shared.state.lock();
        // Nothing more Codex says can be read, so nothing can settle it.
        state.handoff = None;
    }
    let Some((code, signal)) = ended else { return false };
    super::control::settle(&shared, None).await;
    let children: Vec<_> = shared.state.lock().subagents.runs.keys().cloned().collect();
    for call in children {
        super::control::settle(&shared, Some(&call)).await;
    }
    shared.state.lock().work.clear();
    let requested = shared.run.requested();
    if let Some(tap) = &shared.tap {
        tap.exited(code, signal, requested);
    }
    shared.run.exit(code, signal, stderr_tail, requested).await;
    true
}
