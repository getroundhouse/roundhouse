//! Whether someone could be working in this client. Each connection starts in use.

use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use protocol::client::admin::ClientInUse;
use protocol::client::connection::{Activity, ConnectionClient, RPC_TIMEOUT};
use rrpc::{CommandReply, Error};

use crate::{Connection, Reply};

pub(crate) struct InUse(Arc<Shared>);

struct Shared {
    now: Mutex<Now>,
    // Goes at client protocol 7. JSON calls on 6 take turns through the reply.
    sending: Mutex<()>,
    #[cfg(test)]
    waiting_to_send: AtomicUsize,
    #[cfg(test)]
    in_flight: AtomicUsize,
}

struct Now {
    in_use: bool,
    connection: Option<Connection>,
    /// Dropping this wakes a refused report waiting for capacity.
    current: Option<flume::Sender<()>>,
}

impl InUse {
    pub(crate) fn new() -> InUse {
        let now = Now { in_use: true, connection: None, current: None };
        InUse(Arc::new(Shared {
            now: Mutex::new(now),
            sending: Mutex::new(()),
            #[cfg(test)]
            waiting_to_send: AtomicUsize::new(0),
            #[cfg(test)]
            in_flight: AtomicUsize::new(0),
        }))
    }

    #[cfg(test)]
    pub(crate) fn waiting_to_send(&self) -> usize {
        self.0.waiting_to_send.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn in_flight(&self) -> usize {
        self.0.in_flight.load(Ordering::SeqCst)
    }

    pub(crate) fn connected(&self, connection: &Connection) {
        let mut now = self.0.now.lock();
        now.current = None;
        now.connection = Some(connection.clone());
        if !now.in_use {
            drop(self.send(&mut now));
        }
    }

    pub(crate) fn let_go(&self) {
        let mut now = self.0.now.lock();
        now.current = None;
        now.connection = None;
    }

    pub(crate) fn set(&self, in_use: bool) -> Option<Reply<()>> {
        let mut now = self.0.now.lock();
        if std::mem::replace(&mut now.in_use, in_use) != in_use {
            return self.send(&mut now);
        }
        None
    }

    // Activity belongs to the connection, which the hub retires on disconnect. Quit can leave a report pending.
    fn send(&self, now: &mut Now) -> Option<Reply<()>> {
        let connection = now.connection.as_ref().filter(|c| !c.is_disconnected())?;
        // A pipe can serve generated calls in tests while its activity still belongs to the control connection.
        let Some(client) = connection.application_client().filter(|_| connection.application_closed().is_some()) else {
            return Some(self.send_json(connection));
        };
        let activity = if now.in_use { Activity::InUse } else { Activity::Idle };
        let deadline = Instant::now() + RPC_TIMEOUT;
        let client = ConnectionClient::new(client.clone().until(deadline));
        // Reserve order while changing the local value. A slow Idle reply cannot hold up InUse.
        let mut sent = client.set_activity(activity).enqueue();
        let (current, superseded) = flume::bounded(0);
        now.current = Some(current);
        let shared = Arc::downgrade(&self.0);
        let ended = connection.application_ended();
        Some(Reply::without_exit_wait(move || {
            // Only overload proves there was no effect. Give unrelated calls time to release capacity.
            let mut pause = Duration::from_millis(25);
            while let Err(error) = sent.and_then(CommandReply::wait) {
                if error == Error::Unsupported {
                    // A hub without this method counts the connection as in use throughout.
                    return Err(error.into());
                }
                if error == Error::Overloaded && superseded.is_disconnected() {
                    return Err(error.into());
                }
                let left = deadline.saturating_duration_since(Instant::now());
                if error != Error::Overloaded || left <= pause {
                    // Unauthorized proves revocation on this method. Losing an ordered reply
                    // can fence the key. Redial reports the current value without replay.
                    ended(error);
                    return Err(error.into());
                }
                if superseded.recv_timeout(pause) != Err(flume::RecvTimeoutError::Timeout) {
                    return Err(error.into());
                }
                let Some(shared) = shared.upgrade() else { return Err(error.into()) };
                let _now = shared.now.lock();
                if superseded.is_disconnected() {
                    return Err(error.into());
                }
                sent = client.set_activity(activity).enqueue();
                pause *= 2;
            }
            Ok(())
        }))
    }

    // Goes at client protocol 7. On 6 send whatever is newest once the preceding JSON call finishes.
    fn send_json(&self, connection: &Connection) -> Reply<()> {
        let connection = connection.clone();
        let shared = self.0.clone();
        let in_flight = Shared::note_in_flight(&shared);
        Reply::without_exit_wait(move || {
            let _in_turn = shared.lock_sending();
            let in_use = shared.now.lock().in_use;
            let reply = connection.call(ClientInUse { in_use });
            InFlightGuard::finish(in_flight);
            reply
        })
    }
}

#[cfg(test)]
struct InFlightGuard(Arc<Shared>);

#[cfg(test)]
impl InFlightGuard {
    fn finish(_guard: Self) {}
}

#[cfg(test)]
impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(not(test))]
struct InFlightGuard;

#[cfg(not(test))]
impl InFlightGuard {
    fn finish(_guard: Self) {}
}

impl Shared {
    #[cfg(test)]
    fn note_in_flight(shared: &Arc<Self>) -> InFlightGuard {
        shared.in_flight.fetch_add(1, Ordering::SeqCst);
        InFlightGuard(Arc::clone(shared))
    }

    #[cfg(not(test))]
    fn note_in_flight(_shared: &Arc<Self>) -> InFlightGuard {
        InFlightGuard
    }

    #[cfg(test)]
    fn lock_sending(&self) -> parking_lot::MutexGuard<'_, ()> {
        self.waiting_to_send.fetch_add(1, Ordering::SeqCst);
        let guard = self.sending.lock();
        self.waiting_to_send.fetch_sub(1, Ordering::SeqCst);
        guard
    }

    #[cfg(not(test))]
    fn lock_sending(&self) -> parking_lot::MutexGuard<'_, ()> {
        self.sending.lock()
    }
}
