use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use tokio::sync::oneshot;

/// The last start of an instance's worker, which a hub that's stopping can give up on alone. The default is for an
/// instance this hub has started nothing on.
#[derive(Default)]
pub(in crate::hub) struct Start {
    giving_up: Mutex<Option<oneshot::Sender<()>>>,
    unanswered: AtomicBool,
}

impl Start {
    /// The receiver hears if it's given up on.
    pub(in crate::hub) fn new() -> (Arc<Self>, oneshot::Receiver<()>) {
        let (giving_up, given_up) = oneshot::channel();
        (Arc::new(Self { giving_up: Mutex::new(Some(giving_up)), ..Self::default() }), given_up)
    }

    /// Has it dropped where it is, if it's under way.
    pub(in crate::hub) fn give_up(&self) {
        if let Some(under_way) = self.giving_up.lock().take() {
            let _ = under_way.send(());
        }
    }

    /// Waits for the provider to answer `request`, which it may go on with if this is dropped first.
    pub(super) async fn answered<T>(&self, request: impl Future<Output = T>) -> T {
        self.unanswered.store(true, Ordering::SeqCst);
        let answer = request.await;
        self.unanswered.store(false, Ordering::SeqCst);
        answer
    }

    pub(super) fn unanswered(&self) -> bool {
        self.unanswered.load(Ordering::SeqCst)
    }
}
