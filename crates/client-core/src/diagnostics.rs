//! Local measurements for a window watching a hub. No request or response contents are kept.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::ClientError;

pub const SPAN: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IpVersion {
    V4,
    V6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    Loopback,
    Direct(IpVersion),
    Relay,
}

/// The current connection may have no network counters, for example on an in-process transport.
#[derive(Clone, Debug, Default)]
pub struct ConnectionReading {
    pub round: u64,
    pub connected: bool,
    pub network: Option<Network>,
}

#[derive(Clone, Debug, Default)]
pub struct Network {
    /// Selected for sending. An open path need not be selected.
    pub path: Option<Path>,
    /// An open direct path, preferring the selected one when both families are open.
    pub direct: Option<IpVersion>,
    /// The host and any nonstandard port of an open relay path to this hub, even when the selected path is direct.
    pub relay: Option<Arc<str>>,
    pub rtt: Option<Duration>,
    /// The whole connection, including traffic on paths which have since closed.
    pub received: u64,
    pub sent: u64,
    pub packets: u64,
    pub lost: u64,
}

/// Only a dedicated stream tells us which request the first byte belongs to.
#[derive(Default)]
pub struct Progress {
    pub sending: Option<Instant>,
    pub first_byte: Option<Instant>,
    pub received: Option<Instant>,
}

#[derive(Clone, Copy, Debug)]
pub struct Completed {
    pub name: &'static str,
    pub end: Instant,
    pub elapsed: Duration,
    pub queued: Option<Duration>,
    pub first_byte: Option<Duration>,
    pub download: Option<Duration>,
    pub decode: Option<Duration>,
    pub retry: bool,
    pub timeout: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Pending {
    pub count: usize,
    pub oldest: Option<Duration>,
}

#[derive(Default)]
struct State {
    id: u64,
    pending: BTreeMap<u64, Instant>,
    completed: VecDeque<Completed>,
}

impl State {
    fn prune(&mut self, now: Instant) {
        while self.completed.front().is_some_and(|call| now.duration_since(call.end) >= SPAN) {
            self.completed.pop_front();
        }
    }
}

/// Held only by the open cards. A hub can be shown in more than one window.
#[derive(Clone)]
pub struct Requests(Arc<Mutex<State>>);

impl Requests {
    pub fn pending(&self) -> Pending {
        let state = self.0.lock();
        Pending {
            count: state.pending.len(),
            oldest: state.pending.first_key_value().map(|(_, start)| start.elapsed()),
        }
    }

    pub fn completed(&self) -> Vec<Completed> {
        let mut state = self.0.lock();
        state.prune(Instant::now());
        state.completed.iter().copied().collect()
    }
}

#[derive(Default)]
pub(crate) struct Recorder(Mutex<Weak<Mutex<State>>>);

impl Recorder {
    pub(crate) fn watch(&self) -> Requests {
        let mut weak = self.0.lock();
        let state = weak.upgrade().unwrap_or_default();
        *weak = Arc::downgrade(&state);
        Requests(state)
    }

    pub(crate) fn begin<R>(&self, retry: bool) -> Option<Attempt> {
        let name = std::any::type_name::<R>().rsplit("::").next().unwrap_or("Request");
        let mut attempt = self.sent(name)?;
        (attempt.retry, attempt.counts) = (retry, true);
        Some(attempt)
    }

    /// Counts only once [`Attempt::answered`]. Otherwise a read dropped early would look like a fast one.
    pub(crate) fn sent(&self, name: &'static str) -> Option<Attempt> {
        let weak = self.0.lock().clone();
        let live = weak.upgrade()?;
        let mut state = live.lock();
        let start = Instant::now();
        state.id += 1;
        let id = state.id;
        state.pending.insert(id, start);
        Some(Attempt {
            weak,
            id,
            name,
            start,
            retry: false,
            timeout: false,
            counts: false,
            progress: Progress::default(),
        })
    }
}

pub(crate) struct Attempt {
    weak: Weak<Mutex<State>>,
    id: u64,
    name: &'static str,
    start: Instant,
    retry: bool,
    timeout: bool,
    counts: bool,
    pub(crate) progress: Progress,
}

impl Attempt {
    pub(crate) fn answered<T>(mut self, answer: &rrpc::Result<T>) {
        self.timeout = matches!(answer, Err(rrpc::Error::Timeout));
        self.counts = true;
    }

    pub(crate) fn failed(&mut self, error: &ClientError) {
        self.timeout = matches!(error, ClientError::Rpc(rrpc::Error::Timeout));
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        let Some(live) = self.weak.upgrade() else { return };
        let mut state = live.lock();
        state.pending.remove(&self.id);
        if !self.counts {
            return;
        }
        let end = Instant::now();
        state.prune(end);
        let Progress { sending, first_byte, received } = self.progress;
        state.completed.push_back(Completed {
            name: self.name,
            end,
            elapsed: end.duration_since(self.start),
            queued: sending.map(|at| at.duration_since(self.start)),
            first_byte: first_byte.zip(sending).map(|(at, from)| at.duration_since(from)),
            download: received.zip(first_byte).map(|(at, from)| at.duration_since(from)),
            decode: received.map(|at| end.duration_since(at)),
            retry: self.retry,
            timeout: self.timeout,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_the_last_card_releases_the_history_even_with_a_request_in_flight() {
        let recorder = Recorder::default();
        assert!(recorder.begin::<String>(false).is_none());
        let first = recorder.watch();
        let second = recorder.watch();
        let mut request = recorder.begin::<String>(true).unwrap();
        assert_eq!(first.pending().count, 1);
        assert!(second.pending().oldest.is_some());
        request.failed(&rrpc::Error::Timeout.into());
        drop(request);

        assert_eq!(first.pending().count, 0);
        let call = second.completed()[0];
        assert_eq!(call.name, "String");
        assert!(call.timeout && call.retry);
        assert_eq!(call.first_byte, None);
        let late = recorder.begin::<String>(false);
        drop((first, second));
        assert!(recorder.begin::<String>(false).is_none());
        let next = recorder.watch();
        drop(late);
        assert!(next.completed().is_empty());
    }
}
