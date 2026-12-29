use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::process::{ChildStderr, ChildStdout};
use tokio::sync::{mpsc, watch};
use tracing::Instrument as _;

use super::files::{ConversationFiles, effective_home};
use super::launch::Purpose;
use super::notifications;
use super::running::Shared;
use crate::jsonrpc::Rpc;
use crate::stdio;

pub(super) struct ChildPipes {
    pub(super) child: process::GroupChild,
    pub(super) stdout: ChildStdout,
    pub(super) stderr: ChildStderr,
    pub(super) rpc: Arc<Rpc>,
    pub(super) replacing: Arc<AtomicBool>,
    pub(super) child_gone: Arc<AtomicBool>,
    /// Dropped without saying so if the child isn't seen to exit.
    pub(super) exited_tx: watch::Sender<bool>,
}

/// Where `replacing` is set, for a change of mode, only this child's background tasks are settled, and the run goes on.
pub(super) async fn supervise(pipes: ChildPipes, shared: Arc<Shared>) {
    let watching = tokio::spawn(watch(pipes, shared.clone()).in_current_span());
    shared.run.watched_by(watching).await;
}

/// Whether this child was seen to exit. If not, it may still be at work, so nothing it was doing is settled.
async fn watch(pipes: ChildPipes, shared: Arc<Shared>) -> bool {
    let ChildPipes { mut child, stdout, stderr, rpc, replacing, child_gone, exited_tx } = pipes;
    let (tx, rx) = mpsc::channel(256);
    let out = tokio::spawn(stdio::read_json_lines(stdout, shared.tap.clone(), tx).in_current_span());
    let events = tokio::spawn(notifications::read(shared.clone(), rx).in_current_span());
    let err = tokio::spawn(stdio::read_stderr(stderr).in_current_span());
    let wakeup = tokio::spawn(super::wakeup::watch(shared.clone(), child_gone.clone()).in_current_span());
    let status = child.wait().await;
    shared.run.reaped();
    let ended = crate::run::ended(status, child);
    child_gone.store(true, Ordering::SeqCst);
    let replaced = replacing.load(Ordering::SeqCst);
    if !replaced {
        shared.run.mark_gone();
    }
    wakeup.abort();
    let _ = wakeup.await;
    rpc.close().await;
    let stderr_tail = stdio::drain_with_events(out, events, err, shared.context.options.drain_grace).await;
    let Some((code, signal)) = ended else { return false };
    if replaced {
        super::turn::settle_replaced_child(&shared).await;
        if let Some(tap) = &shared.tap {
            tap.exited(code, signal, true);
        }
        exited_tx.send_replace(true);
        return true;
    }
    // The caller can disappear during a title check or discovery. Only the supervisor outlives the child.
    if matches!(shared.context.purpose, Purpose::Title(_) | Purpose::Preflight) {
        let id = shared.state.lock().session_id.clone();
        if let Some(id) = id
            && let Some(home) = effective_home(&shared.context.env, &shared.context.options)
            && let Some(files) = ConversationFiles::of(home, &id)
        {
            files.remove().await;
        }
    }
    super::handoff::look(&shared, super::handoff::Output::Drained).await;
    super::turn::settle_all(&shared).await;
    let requested = shared.run.requested();
    if let Some(tap) = &shared.tap {
        tap.exited(code, signal, requested);
    }
    shared.run.exit(code, signal, stderr_tail, requested).await;
    exited_tx.send_replace(true);
    true
}
