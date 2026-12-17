use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

/// Tells one connection to a worker from another, so what ran on an earlier connection to the same workspace, such as
/// an agent or a terminal's shell, isn't taken for what runs on the current one. In memory only, from 1 as the hub
/// starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct WorkerLinkId(u64);

impl WorkerLinkId {
    pub(crate) fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

impl fmt::Display for WorkerLinkId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
