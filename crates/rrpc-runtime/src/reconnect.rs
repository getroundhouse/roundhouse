//! Drive one authenticated connection on the caller's thread.

use std::time::{Duration, Instant};

#[derive(Clone)]
pub enum State<F> {
    /// An automatic retry keeps the previous failure visible until it connects.
    Connecting(Option<F>),
    CatchingUp,
    Ready,
    Waiting(F),
    /// No further attempt until the caller asks.
    Stopped(F),
}

impl<F> State<F> {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready)
    }

    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Ready | Self::CatchingUp)
    }
}

pub enum Event<F> {
    /// The host needs more startup work before it can report readiness.
    CatchingUp,
    /// Losing readiness after startup counts as a disconnect.
    Pending,
    Ready,
    Closed,
    /// The caller asked to reconnect, resetting the backoff.
    Requested,
    Retry(F),
    Stop(F),
    RetryDue,
    Shutdown,
}

/// Drives one connection on the calling thread until the host reports shutdown.
///
/// The host publishes each change of state, releasing the previous connection when leaving it. A blocking dial
/// authenticates the peer and checks for superseding requests before reporting [`Event::Ready`] or
/// [`Event::CatchingUp`]. The host waits for a request, a change in readiness or the deadline. Report a
/// startup timeout as a failure and the end of a retry delay as [`Event::RetryDue`].
pub fn run<H, F: Clone>(
    host: &mut H,
    catch_up: Duration,
    before_retry: impl Fn(u32) -> Duration,
    connect: fn(&mut H) -> Event<F>,
    wait: fn(&mut H, Option<Instant>) -> Event<F>,
    publish: fn(&mut H, State<F>),
) {
    let mut failures = 0u32;
    let mut state = State::Connecting(None);
    loop {
        let delay = match state {
            State::CatchingUp => Some(catch_up),
            State::Waiting(_) => {
                let delay = before_retry(failures);
                failures = failures.saturating_add(1);
                Some(delay)
            }
            State::Connecting(_) | State::Ready | State::Stopped(_) => None,
        };
        publish(host, state.clone());
        let deadline = delay.map(|delay| Instant::now() + delay);
        state = loop {
            let event = if matches!(state, State::Connecting(_)) { connect(host) } else { wait(host, deadline) };
            match event {
                Event::Shutdown => return,
                Event::CatchingUp => break State::CatchingUp,
                Event::Requested => {
                    failures = 0;
                    break State::Connecting(None);
                }
                Event::Ready if matches!(state, State::Connecting(_) | State::CatchingUp) => {
                    failures = 0;
                    break State::Ready;
                }
                Event::Pending if state.is_ready() => break State::Connecting(None),
                Event::Closed if state.is_connected() => break State::Connecting(None),
                Event::Pending | Event::Closed | Event::Ready => {}
                Event::Retry(reason) => break State::Waiting(reason),
                Event::Stop(reason) => break State::Stopped(reason),
                Event::RetryDue => {
                    if let State::Waiting(reason) = state {
                        break State::Connecting(Some(reason));
                    }
                }
            }
        };
    }
}

#[test]
fn a_dial_can_be_ready_without_a_startup_deadline() {
    let mut states = Vec::<State<()>>::new();
    run(
        &mut states,
        Duration::ZERO,
        |_| panic!("unexpected retry"),
        |_| Event::Ready,
        |_, deadline| {
            assert!(deadline.is_none());
            Event::Shutdown
        },
        Vec::push,
    );
    assert!(matches!(states.as_slice(), [State::Connecting(None), State::Ready]));
}
