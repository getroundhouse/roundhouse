use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

/// A telling reads what's so once it has its turn, so one asked for while another waits is left to that one. A worker
/// that's slow to answer then keeps one telling waiting, rather than one for each change meanwhile.
#[derive(Default)]
pub(super) struct Tellings<T> {
    told: Arc<AsyncMutex<T>>,
    waiting: AtomicBool,
}

impl<T> Tellings<T> {
    pub(super) fn new(told: T) -> Self {
        Self { told: Arc::new(AsyncMutex::new(told)), waiting: AtomicBool::new(false) }
    }

    /// One that is to wait counts as waiting until it has its turn.
    pub(super) fn asked(&self) -> bool {
        !self.waiting.swap(true, Ordering::AcqRel)
    }

    pub(super) async fn turn(&self) -> OwnedMutexGuard<T> {
        let told = self.told.clone().lock_owned().await;
        self.waiting.store(false, Ordering::Release);
        told
    }
}

#[cfg(test)]
mod tests {
    use super::Tellings;

    #[tokio::test]
    async fn a_telling_asked_for_while_another_waits_is_left_to_it() {
        let tellings = Tellings::new(());
        let under_way = tellings.turn().await;

        let asked = [tellings.asked(), tellings.asked(), tellings.asked()];
        drop(under_way);
        let _turn = tellings.turn().await;

        assert_eq!(asked, [true, false, false], "only the first waits");
        assert!(tellings.asked(), "asked for once the one waiting had its turn");
        assert!(!tellings.asked());
    }
}
