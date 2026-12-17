use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use protocol::client::ApiError;

use super::{Hub, off_thread};
use crate::incoming::ClientAccess;
use crate::store::operations::Edit;

impl Hub {
    /// Once the writer admits an edit, shutdown waits through publication even if its caller leaves.
    pub(super) async fn client_edit<R: Send + 'static>(
        self: &Arc<Self>,
        access: ClientAccess,
        request: &rrpc::Operation,
        deadline: Instant,
        apply: impl FnOnce(&Hub, &Edit<'_>) -> Result<Option<R>, ApiError> + Send + 'static,
    ) -> Result<Option<R>, ApiError> {
        let operation = access.operation(request)?;
        let count = Counted::request(self);
        off_thread(move || {
            let edit = Edit { operation, deadline, authorize: &|| access.authorize_registered() };
            let result = apply(&count.hub, &edit)?;
            access.authorize()?;
            Ok::<_, ApiError>(result)
        })
        .await
    }
}

/// Counts one in a count of the hub's for as long as it lives, so the count comes down however what it counts ends:
/// finished, dropped where it waited, or unwinding from a panic.
pub(crate) struct Counted {
    hub: Arc<Hub>,
    count: fn(&Hub) -> &AtomicU32,
}

impl Counted {
    pub(crate) fn client(hub: &Arc<Hub>) -> Counted {
        Counted::new(hub, |hub| &hub.clients)
    }

    /// Counts a request from when it's read until its reply is queued.
    pub(crate) fn request(hub: &Arc<Hub>) -> Counted {
        Counted::new(hub, |hub| &hub.requests)
    }

    fn new(hub: &Arc<Hub>, count: fn(&Hub) -> &AtomicU32) -> Counted {
        count(hub).fetch_add(1, Ordering::Relaxed);
        Counted { hub: hub.clone(), count }
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        (self.count)(&self.hub).fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::Counted;
    use crate::hub::tests::hub_with_worktree;

    #[tokio::test]
    async fn a_count_comes_down_however_what_it_counts_ends() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        let counts = || (hub.clients.load(Ordering::Relaxed), hub.requests.load(Ordering::Relaxed));
        let (client, finished) = (Counted::client(&hub), Counted::request(&hub));
        let waiting = Counted::request(&hub);
        let waiting = tokio::spawn(async move {
            let _waiting = waiting;
            std::future::pending::<()>().await;
        });
        let panicking = Counted::request(&hub);
        let panicking = tokio::spawn(async move {
            let _panicking = panicking;
            panic!("as a request's task could");
        });
        assert_eq!(counts(), (1, 3));

        drop((client, finished));
        waiting.abort();
        assert!(waiting.await.unwrap_err().is_cancelled());
        assert!(panicking.await.unwrap_err().is_panic());

        assert_eq!(counts(), (0, 0));
    }
}
