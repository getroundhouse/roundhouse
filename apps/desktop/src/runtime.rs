//! The desktop app's Tokio runtime handle, app-owned task tracker, and shared shutdown deadline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use client_core::runtime::{AppTasks, spawn_owned};
use gpui_kit::{App, Global};
use parking_lot::Mutex;
use tokio::runtime::Handle;
use tokio::task::JoinSet;

#[derive(Clone, Default)]
pub(crate) struct ShutdownDeadline(Arc<Mutex<Option<Instant>>>);

impl ShutdownDeadline {
    pub(crate) fn begin(&self, wait: Duration) -> Instant {
        *self.0.lock().get_or_insert_with(|| Instant::now() + wait)
    }

    pub(crate) fn clear(&self) {
        *self.0.lock() = None;
    }

    pub(crate) fn take(&self) -> Option<Instant> {
        self.0.lock().take()
    }

    #[cfg(any(test, feature = "testing"))]
    fn get(&self) -> Option<Instant> {
        *self.0.lock()
    }
}

struct AppRuntime {
    tasks: AppTasks,
    deadline: ShutdownDeadline,
}

impl Global for AppRuntime {}

pub(crate) fn install(handle: Handle, deadline: ShutdownDeadline, cx: &mut App) {
    cx.set_global(AppRuntime { tasks: AppTasks::new(handle), deadline });
}

pub(crate) fn ensure_for_window(handle: Handle, cx: &mut App) {
    if !cx.has_global::<AppRuntime>() {
        install(handle, ShutdownDeadline::default(), cx);
    }
}

pub(crate) fn try_handle(cx: &App) -> Option<Handle> {
    cx.try_global::<AppRuntime>().map(|runtime| runtime.tasks.handle().clone())
}

pub(crate) fn tasks(cx: &App) -> Option<AppTasks> {
    cx.try_global::<AppRuntime>().map(|runtime| runtime.tasks.clone())
}

pub(crate) fn begin_shutdown_deadline(wait: Duration, cx: &App) -> Instant {
    cx.try_global::<AppRuntime>().map_or_else(|| Instant::now() + wait, |runtime| runtime.deadline.begin(wait))
}

pub(crate) fn clear_shutdown_deadline(cx: &mut App) {
    if let Some(runtime) = cx.try_global::<AppRuntime>() {
        runtime.deadline.clear();
    }
    crate::app::clear_rrpc_cutoff(cx);
}

#[cfg(any(test, feature = "testing"))]
pub fn app_tasks(cx: &App) -> Option<AppTasks> {
    tasks(cx)
}

/// Let a test control when the app first polls submitted work independently of the hub.
#[cfg(any(test, feature = "testing"))]
pub fn use_app_runtime(handle: Handle, cx: &mut App) {
    install(handle, ShutdownDeadline::default(), cx);
}

#[cfg(any(test, feature = "testing"))]
pub fn shutdown_deadline(cx: &App) -> Option<Instant> {
    cx.try_global::<AppRuntime>().and_then(|runtime| runtime.deadline.get())
}

/// All waits must make progress while GPUI holds the main thread. Dropping this future
/// stops the observers, leaving the work alive if the user cancels Quit.
pub(crate) async fn wait_all_on(tasks: AppTasks, pending: Vec<flume::Receiver<()>>, by: Instant) {
    if by <= Instant::now() {
        return;
    }
    let runtime = tasks.handle().clone();
    let _ = spawn_owned(&runtime, async move {
        let mut waits = JoinSet::new();
        for item in pending {
            waits.spawn(async move {
                let _ = item.recv_async().await;
            });
        }
        waits.spawn(async move { tasks.wait().await });
        let _ = tokio::time::timeout_at(by.into(), async { while waits.join_next().await.is_some() {} }).await;
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn quit_observes_all_receivers_while_app_work_is_running() {
        let tasks = AppTasks::new(Handle::current());
        let (first, a) = flume::bounded(0);
        let (second, b) = flume::bounded(0);
        // The second receiver must be polled before the first can finish.
        let mut finished = tasks.submit(async move {
            second.send_async(()).await.unwrap();
            first.send_async(()).await.unwrap();
        });
        let by = Instant::now() + waiting::LIMIT;
        wait_all_on(tasks, vec![a, b], by).await;
        assert_eq!(finished.try_recv(), Ok(()));
    }
}
