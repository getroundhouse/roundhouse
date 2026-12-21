//! Waits by tokio's clock. On a paused clock, a wait moves the clock on as it waits, and its limit is a time on that
//! clock.

use std::fmt::Display;
use std::future::{Future, ready};
use std::time::Duration;

use tokio::time::Instant;

use crate::pace::Pace;

pub async fn wait(what: impl Display, done: impl FnMut() -> bool) {
    until(crate::LIMIT, format!("timed out waiting for {what}"), done).await;
}

/// Panics with the last `Err` it gave once [`crate::LIMIT`] has passed.
pub async fn wait_ok<T, E: Display>(found: impl FnMut() -> Result<T, E>) -> T {
    until_ok(crate::LIMIT, found).await
}

/// `found` is called again for each look, so the future it gives can't borrow what the closure holds, and moves in
/// what it needs: `|| async move { connect(socket).await }`.
pub async fn wait_ok_async<T, E: Display, F>(found: impl FnMut() -> F) -> T
where
    F: Future<Output = Result<T, E>>,
{
    until_ok_async(crate::LIMIT, found).await
}

/// Bounds the whole future, including a receive that never completes.
pub async fn for_signal<F: Future>(what: impl Display, signal: F) -> F::Output {
    tokio::time::timeout(crate::LIMIT, signal).await.unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

pub async fn until(limit: Duration, failure: impl Display, mut done: impl FnMut() -> bool) {
    until_ok(limit, || if done() { Ok(()) } else { Err(&failure) }).await;
}

pub async fn until_ok<T, E: Display>(limit: Duration, mut found: impl FnMut() -> Result<T, E>) -> T {
    until_ok_async(limit, || ready(found())).await
}

/// `found` is called again for each look, so the future it gives can't borrow what the closure holds, and moves in
/// what it needs: `|| async move { connect(socket).await }`.
pub async fn until_ok_async<T, E: Display, F>(limit: Duration, found: impl FnMut() -> F) -> T
where
    F: Future<Output = Result<T, E>>,
{
    match looking(limit, found).await {
        Ok(found) => found,
        Err(failure) => panic!("{failure}"),
    }
}

pub async fn up_to(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    looking(limit, || ready(if done() { Ok(()) } else { Err(()) })).await.is_ok()
}

/// Kept for existing tests. To move a paused clock, use `tokio::time::advance`.
pub async fn for_what_mustnt_happen(bound: Duration) {
    pause(bound).await;
}

async fn looking<T, E, F>(limit: Duration, mut found: impl FnMut() -> F) -> Result<T, E>
where
    F: Future<Output = Result<T, E>>,
{
    let (started, started_by_the_system) = (Instant::now(), std::time::Instant::now());
    let mut pace = Pace::new();
    loop {
        match found().await {
            Ok(found) => return Ok(found),
            Err(failure) if started.elapsed() >= limit => return Err(failure),
            Err(_) => {
                let ahead = started.elapsed().saturating_sub(started_by_the_system.elapsed());
                pause(pace.next_pause_ahead(ahead)).await;
            }
        }
    }
}

#[expect(clippy::disallowed_methods, reason = "where the waits in a task sleep, each for what its name says")]
async fn pause(pause: Duration) {
    tokio::time::sleep(pause).await;
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    #[tokio::test]
    async fn a_wait_returns_once_what_it_waits_for_holds() {
        let done = Arc::new(AtomicBool::new(false));
        let mut looks = 0;

        wait("the other task to set the flag", || {
            looks += 1;
            if looks == 2 {
                let done = done.clone();
                tokio::spawn(async move { done.store(true, Ordering::SeqCst) });
            }
            done.load(Ordering::SeqCst)
        })
        .await;

        assert!(looks > 2, "it looked again after it was set, {looks} times in all");
    }

    #[tokio::test(start_paused = true)]
    async fn a_signal_returns_the_answer() {
        let (send, receive) = tokio::sync::oneshot::channel();
        send.send(42).unwrap();
        assert_eq!(for_signal("the answer", receive).await.unwrap(), 42);
    }

    #[tokio::test(start_paused = true)]
    #[should_panic(expected = "timed out waiting for the gate to open")]
    async fn a_missing_signal_names_what_never_arrived() {
        for_signal("the gate to open", crate::Gate::closed().opened()).await;
    }

    #[tokio::test(start_paused = true)]
    #[should_panic(expected = "timed out waiting for the flag")]
    async fn a_condition_that_never_holds_names_what_was_missing() {
        wait("the flag", || false).await;
    }

    #[tokio::test(start_paused = true)]
    #[should_panic(expected = "only 3")]
    async fn a_wait_fails_with_what_it_last_found_once_its_limit_on_tokio_s_clock_has_passed() {
        let mut found = 0;

        until_ok_async(Duration::from_mins(1), || {
            found = (found + 1).min(3);
            let found = format!("only {found}");
            async move { Err::<(), _>(found) }
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_up_to_a_limit_says_whether_what_it_waited_for_held() {
        let started = Instant::now();

        let never = up_to(Duration::from_secs(60), || false).await;

        assert!(!never);
        assert!(started.elapsed() >= Duration::from_secs(60), "{:?}", started.elapsed());
    }
}
