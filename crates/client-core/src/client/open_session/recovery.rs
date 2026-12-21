//! A chat retries its reads together. Only the selected window and the last view
//! survive an attempt, so late deliveries cannot reach the replacement watches.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::super::follow::{FollowError, Shared};
use super::source::SessionSource;
use crate::Connection;
use crate::session_log::{ChatRetry, SessionLog};

type Chat = Shared<Arc<SessionLog>>;

impl SessionSource {
    pub(super) fn run(
        mut self,
        mut connection: Option<Connection>,
        shared: &Chat,
        woken: &flume::Receiver<()>,
        delays: [Duration; 3],
    ) {
        let mut remaining = delays.into_iter();
        let mut due = None;
        loop {
            if let Some(next) = shared.reconnect.lock().take() {
                self.stop();
                connection = Some(next);
                due = None;
                remaining = delays.into_iter();
                if shared.held.lock().retry.is_some() {
                    warning(shared, Some(ChatRetry::Reconnecting));
                }
            }
            if let Some(current) = &connection
                && due.is_none_or(|at| Instant::now() >= at)
                && shared.held.lock().retry != Some(ChatRetry::Available)
            {
                due = None;
                match self.receive(current, shared) {
                    Ok(changed) => {
                        if !shared.connected.load(Ordering::SeqCst) && self.caught_up(&shared.held) {
                            remaining = delays.into_iter();
                            warning(shared, None);
                            shared.caught_up_unless_newer();
                        } else if changed {
                            shared.changed();
                        }
                    }
                    Err(error) => {
                        self.stop();
                        shared.connected.store(false, Ordering::SeqCst);
                        if error.is_not_found() || current.is_disconnected() || current.application_client().is_none() {
                            connection = None;
                            warning(shared, None);
                        } else if error.needs_a_person() || error.is_unsupported() {
                            connection = None;
                            warning(shared, None);
                            shared.failed(FollowError::Asked(error));
                        } else if let Some(delay) = remaining.next() {
                            due = Some(Instant::now() + delay);
                        } else {
                            remaining = delays.into_iter();
                            warning(shared, Some(ChatRetry::Available));
                        }
                        shared.changed();
                    }
                }
            }
            // A move during backoff updates the next request without cutting the wait short.
            // A new connection or the last handle going away interrupts the wait.
            let closed = match due {
                Some(at) => matches!(woken.recv_deadline(at), Err(flume::RecvTimeoutError::Disconnected)),
                None => woken.recv().is_err(),
            };
            if closed {
                return;
            }
        }
    }
}

fn warning(shared: &Chat, retry: Option<ChatRetry>) {
    let mut log = shared.held.lock();
    if log.retry != retry {
        Arc::make_mut(&mut log).retry = retry;
        shared.changed();
    }
}
