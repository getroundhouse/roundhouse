use std::fmt::Display;
use std::time::{Duration, Instant};

use crate::pace::Pace;

#[track_caller]
pub fn wait(what: impl Display, done: impl FnMut() -> bool) {
    until(crate::LIMIT, format_args!("timed out waiting for {what}"), done);
}

/// Panics with the last `Err` it gave once [`crate::LIMIT`] has passed.
#[track_caller]
pub fn wait_ok<T, E: Display>(found: impl FnMut() -> Result<T, E>) -> T {
    until_ok(crate::LIMIT, found)
}

/// Once [`crate::LIMIT`] has passed, panics with `timed out waiting for {what}: ` and what `said` makes of `on`, such
/// as what a window last drew. `said` is called only then. Both take `on` rather than capturing it, since both would
/// borrow it.
#[track_caller]
pub fn wait_or_say<S: ?Sized>(
    what: impl Display,
    on: &mut S,
    done: impl FnMut(&mut S) -> bool,
    said: impl FnOnce(&mut S) -> String,
) {
    until_or_say(crate::LIMIT, what, on, done, said);
}

#[track_caller]
pub fn until(limit: Duration, failure: impl Display, mut done: impl FnMut() -> bool) {
    until_ok(limit, || if done() { Ok(()) } else { Err(&failure) });
}

/// Panics with the last `Err` it gave once `limit` has passed.
#[track_caller]
pub fn until_ok<T, E: Display>(limit: Duration, found: impl FnMut() -> Result<T, E>) -> T {
    match looking(limit, found) {
        Ok(found) => found,
        Err(failure) => panic!("{failure}"),
    }
}

/// Once `limit` has passed, panics with `timed out waiting for {what}: ` and what `said` makes of `on`, such as what a
/// window last drew. `said` is called only then. Both take `on` rather than capturing it, since both would borrow it.
#[track_caller]
pub fn until_or_say<S: ?Sized>(
    limit: Duration,
    what: impl Display,
    on: &mut S,
    mut done: impl FnMut(&mut S) -> bool,
    said: impl FnOnce(&mut S) -> String,
) {
    let held = looking(limit, || if done(on) { Ok(()) } else { Err(()) }).is_ok();
    assert!(held, "timed out waiting for {what}: {}", said(on));
}

pub fn up_to(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    looking(limit, || if done() { Ok(()) } else { Err(()) }).is_ok()
}

/// Kept for existing tests. For a negative assertion, wait for evidence that the work finished first.
pub fn for_what_mustnt_happen(bound: Duration) {
    pause(bound);
}

fn looking<T, E>(limit: Duration, mut found: impl FnMut() -> Result<T, E>) -> Result<T, E> {
    let deadline = now() + limit;
    let mut pace = Pace::new();
    loop {
        match found() {
            Ok(found) => return Ok(found),
            Err(failure) if now() >= deadline => return Err(failure),
            Err(_) => pause(pace.next_pause()),
        }
    }
}

#[cfg(not(test))]
fn now() -> Instant {
    Instant::now()
}

#[cfg(not(test))]
#[expect(clippy::disallowed_methods, reason = "where the waits that block a thread sleep, each for what its name says")]
fn pause(pause: Duration) {
    std::thread::sleep(pause);
}

#[cfg(test)]
thread_local! {
    static CLOCK: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn now() -> Instant {
    CLOCK.with(std::cell::Cell::get).unwrap_or_else(Instant::now)
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "where the waits that block a thread sleep, each for what its name says")]
fn pause(step: Duration) {
    let advanced = CLOCK.with(|clock| {
        let current = clock.get()?;
        clock.set(Some(current + step));
        Some(())
    });
    if advanced.is_none() {
        std::thread::sleep(step);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Barrier};

    use super::*;

    #[test]
    fn a_wait_returns_once_what_it_waits_for_holds() {
        let (done, set) = (Arc::new(AtomicBool::new(false)), Arc::new(Barrier::new(2)));
        let setting = std::thread::spawn({
            let (done, set) = (done.clone(), set.clone());
            move || {
                set.wait();
                done.store(true, Ordering::SeqCst);
            }
        });
        let mut looks = 0;

        wait("the other thread to set the flag", || {
            looks += 1;
            // Read before it's let go, so the look that lets it go never sees it set, however soon it's set.
            let held = done.load(Ordering::SeqCst);
            if looks == 2 {
                set.wait();
            }
            held
        });

        setting.join().unwrap();
        assert!(looks > 2, "it looked again after it was set, {looks} times in all");
    }

    struct PausedClock;

    impl PausedClock {
        fn start() -> Self {
            CLOCK.with(|clock| clock.set(Some(Instant::now())));
            Self
        }
    }

    impl Drop for PausedClock {
        fn drop(&mut self) {
            CLOCK.with(|clock| clock.set(None));
        }
    }

    #[test]
    #[should_panic(expected = "it never held")]
    fn a_wait_fails_with_what_it_was_given_once_its_limit_has_passed() {
        let _clock = PausedClock::start();
        until(crate::LIMIT, "it never held", || false);
    }

    #[test]
    #[should_panic(expected = "only 3")]
    fn a_wait_for_what_s_found_fails_with_what_it_last_found() {
        let _clock = PausedClock::start();
        let mut found = 0;

        wait_ok(|| -> Result<(), String> {
            found = (found + 1).min(3);
            Err(format!("only {found}"))
        });
    }

    #[test]
    #[should_panic(expected = "timed out waiting for the door: it said 3 looks")]
    fn a_wait_that_says_what_there_was_says_it_only_once_its_limit_has_passed() {
        let _clock = PausedClock::start();
        let mut looks = 0;

        wait_or_say(
            "the door",
            &mut looks,
            |looks| {
                *looks = (*looks + 1).min(3);
                false
            },
            |looks| format!("it said {looks} looks"),
        );
    }

    #[test]
    fn a_wait_up_to_a_limit_says_whether_what_it_waited_for_held() {
        let _clock = PausedClock::start();
        let mut looks = 0;

        let held = up_to(crate::LIMIT, || {
            looks += 1;
            looks == 3
        });
        let before = now();
        let never = up_to(crate::LIMIT, || false);
        let advanced = now().duration_since(before);

        assert!(held);
        assert!(!never);
        assert!(advanced >= crate::LIMIT, "{advanced:?}");
    }
}
