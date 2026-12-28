use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::SystemTime;

use crate::registration::NowMs;

/// The time a hub and the function both have, which moves only as a test says.
#[derive(Clone)]
pub(super) struct Clock(Arc<AtomicI64>);

impl Clock {
    pub(super) fn at(ms: i64) -> Self {
        Self(Arc::new(AtomicI64::new(ms)))
    }

    /// For a test that checks a certificate's dates by the real time.
    pub(super) fn now() -> Self {
        let since_1970 = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
        Self::at(since_1970.as_millis().try_into().unwrap())
    }

    pub(super) fn set(&self, ms: i64) {
        self.0.store(ms, Ordering::SeqCst);
    }

    pub(super) fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }

    pub(super) fn reader(&self) -> NowMs {
        let clock = self.clone();
        Box::new(move || clock.now_ms())
    }
}
