use std::time::Duration;

/// Nothing is waiting for what's left on the blocking threads by then, and some never ends: a database write the stop
/// cut off, or on Windows, tokio's read of a pipe that something an agent left running holds open.
const EXIT_GRACE: Duration = Duration::from_secs(1);

/// A runtime dropped as a panic unwinds waits for its blocking threads with no limit, so a panic is caught to let it go
/// within [`EXIT_GRACE`].
pub(crate) fn run_to_end<F: Future>(role: F) -> std::io::Result<F::Output> {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    // Nothing `role` left is used after a panic: the runtime only shuts down, and the panic carries on.
    let output = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runtime.block_on(role)));
    runtime.shutdown_timeout(EXIT_GRACE);
    Ok(output.unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_ends_without_waiting_for_a_blocking_thread_that_never_does() {
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            run_to_end(async {
                // As a read of a pipe that something left running holds open.
                drop(tokio::task::spawn_blocking(|| {
                    loop {
                        std::thread::park();
                    }
                }));
            })
            .unwrap();
            done.send(()).unwrap();
        });

        assert!(finished.recv_timeout(Duration::from_secs(10)).is_ok(), "it waited for the blocking thread");
    }

    #[test]
    fn a_role_that_panics_ends_without_waiting_for_a_blocking_thread_that_never_does() {
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let ran = std::panic::catch_unwind(|| {
                run_to_end(async {
                    drop(tokio::task::spawn_blocking(|| {
                        loop {
                            std::thread::park();
                        }
                    }));
                    panic!("the role panics");
                })
            });
            done.send(ran.is_err()).unwrap();
        });

        let panicked = finished.recv_timeout(Duration::from_secs(10));
        assert_eq!(panicked, Ok(true), "it waited for the blocking thread, or didn't pass the panic on");
    }
}
