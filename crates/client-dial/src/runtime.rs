use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use tokio::runtime::{Builder, Handle, Runtime, RuntimeFlavor};

/// Keep the runtime alive until all client connections have closed. Wait for async
/// work before shutdown. Tokio stops it at the next yield and gives running blocking
/// work the remaining time. Inside another runtime, shutdown cannot wait.
pub struct ClientRuntime {
    runtime: Option<Runtime>,
    handle: Handle,
}

impl ClientRuntime {
    pub fn new(thread_name: &str) -> io::Result<Self> {
        let runtime = Builder::new_multi_thread().enable_all().thread_name(thread_name).build()?;
        let handle = runtime.handle().clone();
        Ok(Self { runtime: Some(runtime), handle })
    }

    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    /// Share the app's remaining shutdown budget with the blocking pool.
    /// Running blocking tasks can continue past the deadline.
    pub fn shutdown_until(mut self, deadline: Instant) {
        self.shutdown(deadline.saturating_duration_since(Instant::now()));
    }

    fn shutdown(&mut self, timeout: Duration) {
        let Some(runtime) = self.runtime.take() else { return };
        // Blocking shutdown inside an async host (for example a daemon test) panics.
        if Handle::try_current().is_ok() {
            runtime.shutdown_background();
        } else {
            runtime.shutdown_timeout(timeout);
        }
    }
}

impl Drop for ClientRuntime {
    fn drop(&mut self) {
        // As in process::runtime, a blocking operation can outlive its caller indefinitely.
        self.shutdown(Duration::from_secs(1));
    }
}

/// Wait for a client operation on a synchronous caller's thread. A single-threaded
/// runtime cannot drive its own timers while that thread is blocked.
pub fn block_on<F: Future + Send>(runtime: &Handle, future: F) -> io::Result<F::Output>
where
    F::Output: Send,
{
    let Ok(current) = Handle::try_current() else {
        return Ok(runtime.block_on(future));
    };
    let result = if current.id() != runtime.id() {
        // Leave the other runtime's context intact, including on a single-threaded runtime.
        std::thread::scope(|scope| scope.spawn(|| runtime.block_on(future)).join())
    } else if current.runtime_flavor() == RuntimeFlavor::CurrentThread {
        return Err(io::Error::other("cannot block on the current single-threaded runtime"));
    } else {
        // A disconnect watcher can drop the last link on the only worker. Hand its
        // queue to Tokio so the endpoint close and its timeout can make progress.
        tokio::task::block_in_place(|| catch_unwind(AssertUnwindSafe(|| runtime.block_on(future))))
    };
    result.map_err(|_| io::Error::other("the wait on the client runtime ended in a panic"))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;

    use super::*;

    #[test]
    fn shutdown_bounds_the_wait_for_running_blocking_work() {
        for budget in [None, Some(Duration::ZERO), Some(Duration::from_millis(50))] {
            let runtime = ClientRuntime::new("test-client").unwrap();
            assert_eq!(runtime.handle().runtime_flavor(), RuntimeFlavor::MultiThread);
            let (started, ready) = mpsc::channel();
            let (release, wait) = mpsc::channel::<()>();
            let (done, finished) = mpsc::channel();
            runtime.handle().spawn_blocking(move || {
                started.send(()).unwrap();
                let _ = wait.recv();
            });
            ready.recv_timeout(waiting::LIMIT).expect("blocking task to start");
            let shutdown = thread::spawn(move || {
                let start = Instant::now();
                match budget {
                    Some(time) => runtime.shutdown_until(start + time),
                    None => drop(runtime),
                }
                done.send(start.elapsed()).unwrap();
            });
            let elapsed = finished.recv_timeout(waiting::LIMIT).expect("runtime shutdown to return");
            drop(release);
            shutdown.join().unwrap();
            if let Some(time) = budget {
                assert!(elapsed >= time && elapsed < Duration::from_secs(1), "budget {time:?}, waited {elapsed:?}");
            }
        }
    }

    #[tokio::test]
    async fn an_async_host_can_drop_a_client_runtime() {
        let client = ClientRuntime::new("test-client-drop").unwrap();
        client.handle().spawn(async {}).await.unwrap();
        drop(client);
    }

    #[test]
    fn block_on_runs_on_supplied_runtime_from_plain_threads_and_other_runtimes() {
        let client = ClientRuntime::new("test-client-block-on").unwrap();
        let target = client.handle().id();
        let check = || assert_eq!(block_on(client.handle(), async { Handle::current().id() }).unwrap(), target);
        check();
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async { check() });
        tokio::runtime::Builder::new_multi_thread().worker_threads(1).build().unwrap().block_on(async { check() });
    }

    #[test]
    fn block_on_refuses_to_deadlock_on_same_current_thread_runtime() {
        let current = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        current.block_on(async {
            let err = block_on(&Handle::current(), async { 1 }).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::Other);
        });
    }

    #[test]
    fn block_on_from_a_single_multi_thread_worker_does_not_deadlock() {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let handle = runtime.handle().clone();
        let result = runtime.block_on(async move {
            tokio::spawn(async move { block_on(&handle, async { tokio::spawn(async { 42 }).await.unwrap() }) })
                .await
                .unwrap()
                .unwrap()
        });
        assert_eq!(result, 42);
    }
}
