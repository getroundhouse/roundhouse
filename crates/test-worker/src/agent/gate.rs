use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::Notify;

/// In-process synchronization gate letting a test hold a scripted agent turn until the test opens it.
#[derive(Clone, Default)]
pub struct AgentGate(Arc<GateInner>);

#[derive(Default)]
struct GateInner {
    open: AtomicBool,
    notify: Notify,
}

impl AgentGate {
    pub fn new() -> Self {
        Self::default()
    }

    /// Releases every task waiting on this gate (and makes future [`wait`](Self::wait) calls return immediately).
    pub fn open(&self) {
        self.0.open.store(true, Ordering::Release);
        self.0.notify.notify_waiters();
    }

    pub fn is_open(&self) -> bool {
        self.0.open.load(Ordering::Acquire)
    }

    /// Waits until [`open`](Self::open) is called.
    pub async fn wait(&self) {
        loop {
            let notified = self.0.notify.notified();
            if self.is_open() {
                return;
            }
            notified.await;
        }
    }
}
