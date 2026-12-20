//! Shared Tokio runtime for in-process test hubs so each test doesn't pay thread-pool setup or teardown.

use std::sync::LazyLock;

use tokio::runtime::{Builder, Handle, Runtime};

#[expect(clippy::expect_used, reason = "test-only shared runtime; failing to start threads should panic loudly")]
static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .thread_name("test-hub")
        .build()
        .expect("building the shared test-hub Tokio runtime")
});

/// Handle to the shared multi-threaded Tokio runtime hosting in-process test hubs and workers.
pub(crate) fn handle() -> Handle {
    RUNTIME.handle().clone()
}

/// Runs a test's future on the hub's runtime from a synchronous test thread. Build and drop the hub outside it.
pub fn block_on<F: std::future::Future>(future: F) -> F::Output {
    RUNTIME.block_on(future)
}

/// How many tasks are alive on the shared runtime, for a test that every task a hub starts ends with it.
pub fn live_tasks() -> usize {
    RUNTIME.metrics().num_alive_tasks()
}

struct Running(tokio::task::JoinHandle<()>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(crate) fn schedule(work: client_core::Work) -> client_core::Scheduled {
    Box::new(Running(handle().spawn(work)))
}
