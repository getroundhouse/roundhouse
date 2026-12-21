//! Task ownership on the runtime supplied by a client app.

use tokio::runtime::Handle;
use tokio::sync::oneshot;
pub use tokio_util::task::AbortOnDropHandle;
use tokio_util::task::TaskTracker;

/// Drop the handle to request cancellation. Use [`AbortOnDropHandle::detach`] only
/// when the task has a separate stop condition.
#[track_caller]
pub fn spawn_owned<F>(runtime: &Handle, work: F) -> AbortOnDropHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    AbortOnDropHandle::new(runtime.spawn(work))
}

/// Work the app agrees to wait for even after the requesting view closes.
/// Submit the whole operation if Quit should cover work outside the rRPC command drain.
#[derive(Clone)]
pub struct AppTasks {
    runtime: Handle,
    tracker: TaskTracker,
}

impl AppTasks {
    pub fn new(runtime: Handle) -> Self {
        Self { runtime, tracker: TaskTracker::new() }
    }

    pub fn handle(&self) -> &Handle {
        &self.runtime
    }

    /// Registers the task before returning. Dropping the receiver only gives up the result.
    #[track_caller]
    pub fn submit<F>(&self, work: F) -> oneshot::Receiver<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        let (send, receive) = oneshot::channel();
        self.tracker.spawn_on(
            async move {
                let _ = send.send(work.await);
            },
            &self.runtime,
        );
        receive
    }

    /// A test can release a held task once the app has begun its first wait.
    #[cfg(any(test, feature = "testing"))]
    pub fn wait_started(&self) -> bool {
        self.tracker.is_closed()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn is_empty(&self) -> bool {
        self.tracker.is_empty()
    }

    /// Waits until the group first empties, even if some tasks failed. New tasks can join during the wait.
    /// Cancelling the wait leaves tasks running, and the app can submit more work and wait again.
    pub async fn wait(&self) {
        // Closing lets an empty tracker finish a wait. It still accepts new tasks.
        self.tracker.close();
        self.tracker.wait().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn is_ready(future: impl Future<Output = ()>) -> bool {
        tokio::select! {
            biased;
            () = future => true,
            () = std::future::ready(()) => false,
        }
    }

    #[tokio::test]
    async fn dropping_an_owned_task_cancels_it_unless_detached() {
        let runtime = Handle::current();
        let (mut send, receive) = oneshot::channel::<()>();
        let cancelled = spawn_owned(&runtime, receive);
        drop(cancelled);
        waiting::task::for_signal("cancelled task receiver to close", send.closed()).await;

        let (release, gate) = oneshot::channel();
        let (done, finished) = oneshot::channel();
        let owned = spawn_owned(&runtime, async move {
            gate.await.unwrap();
            done.send(7).unwrap();
        });
        drop(owned.detach());
        release.send(()).unwrap();
        assert_eq!(waiting::task::for_signal("detached task result", finished).await, Ok(7));
    }

    #[tokio::test]
    async fn quit_sees_work_before_first_poll_and_can_wait_again_after_timeout() {
        let tasks = AppTasks::new(Handle::current());
        let (release, gate) = oneshot::channel();
        let (done, finished) = oneshot::channel();
        drop(tasks.submit(async move {
            gate.await.unwrap();
            done.send(()).unwrap();
        }));
        assert_eq!(tasks.tracker.len(), 1);
        assert!(!is_ready(tasks.wait()).await);
        let next = tasks.submit(async { 7 });
        release.send(()).unwrap();
        waiting::task::for_signal("submitted tasks to finish", tasks.wait()).await;
        assert_eq!(finished.await, Ok(()));
        assert_eq!(next.await, Ok(7));
        assert!(tasks.tracker.is_empty());
    }

    #[tokio::test]
    async fn quit_includes_work_submitted_during_the_wait_and_survives_a_panic() {
        let tasks = AppTasks::new(Handle::current());
        let nested = tasks.clone();
        let (release, gate) = oneshot::channel();
        let (done, finished) = oneshot::channel();
        let parent = tasks.submit(async move {
            drop(nested.submit(async move {
                gate.await.unwrap();
                done.send(()).unwrap();
            }));
        });
        let failed = tasks.submit(async { panic!("task failed") });
        let mut waiting = std::pin::pin!(tasks.wait());
        assert!(!is_ready(&mut waiting).await);
        parent.await.unwrap();
        assert!(failed.await.is_err());
        assert!(!is_ready(&mut waiting).await);
        release.send(()).unwrap();
        waiting::task::for_signal("nested tasks to finish", waiting).await;
        assert_eq!(finished.await, Ok(()));
    }
}
