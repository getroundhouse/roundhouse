use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use parking_lot::Mutex;
use rrpc_core::{
    Change, Context, Cursor, Error, Event, EventFeed, EventPolicy, Feed, History, Message, Result, SourceId, Step,
    encode,
};
use tokio::sync::watch;
use uuid::Uuid;

/// Share one timeline between sources whose effects must interleave. The caller
/// submits in source order, before dispatching work that could overtake it.
#[derive(Clone, Default)]
pub struct Timeline(Arc<Mutex<HashMap<Vec<u8>, u64>>>);

struct Log<E> {
    released: u64,
    events: VecDeque<Event<E, u64>>,
    bytes: usize,
    sizes: VecDeque<usize>,
}

impl<E> Log<E> {
    fn end(&self) -> u64 {
        self.released + self.events.len() as u64
    }

    fn remove(&mut self) {
        if self.events.pop_front().is_some() {
            self.bytes -= self.sizes.pop_front().unwrap_or_default();
            self.released += 1;
        }
    }
}

struct Source<E> {
    id: SourceId,
    policy: EventPolicy<E>,
    timeline: Timeline,
    max_bytes: usize,
    frame_bytes: usize,
    log: Mutex<Log<E>>,
    changed: watch::Sender<u64>,
}

/// Retention covers receiver restarts while this source survives. A new
/// producer allocates a new generation, even for the same logical source.
#[derive(Clone)]
pub struct Outbox<E>(Arc<Source<E>>);

impl<E: Message + Clone + Sync> Outbox<E> {
    /// `max_bytes` bounds the retained log. Set `delivery.frame_bytes` to a size
    /// supported by every server and reader of this source for its entire retention
    /// period. This limit is fixed at construction and is never negotiated dynamically.
    pub fn new(
        source: [u8; 16],
        policy: EventPolicy<E>,
        timeline: Timeline,
        max_bytes: usize,
        delivery: crate::Limits,
    ) -> Result<Self> {
        if policy.ordering.is_some() && !policy.processing.retained() {
            return Err(Error::Unsupported);
        }
        Ok(Self(Arc::new(Source {
            id: SourceId { source, generation: *Uuid::new_v4().as_bytes() },
            policy,
            timeline,
            max_bytes,
            frame_bytes: delivery.frame_bytes,
            changed: watch::channel(0).0,
            log: Mutex::new(Log { released: 0, events: VecDeque::new(), sizes: VecDeque::new(), bytes: 0 }),
        })))
    }

    pub fn released(&self) -> Cursor {
        Cursor { source: self.0.id, through: self.0.log.lock().released }
    }

    pub fn publish(&self, value: E) -> Result<Cursor> {
        let source = &self.0;
        let key = source.policy.ordering.map(|key| key(&value)).transpose()?;
        let mut log = source.log.lock();
        let position = log.end().checked_add(1).ok_or(Error::Overloaded)?;
        let mut steps = source.timeline.0.lock();
        let step = if let Some(key) = key {
            let number = steps.get(&key).copied().unwrap_or(0).checked_add(1).ok_or(Error::Overloaded)?;
            Some(Step { key, number })
        } else {
            None
        };
        let event = Event { method: source.policy.method.into(), source: source.id, position, value, step };
        let bytes = encode(&event)?;
        let size = bytes.len();
        if size > source.max_bytes {
            return Err(Error::TooLarge);
        }
        if source.policy.processing.retained() {
            crate::frame::bounded(crate::frame::Frame::Value(bytes, position), source.frame_bytes)?;
        }
        while size > source.max_bytes - log.bytes {
            if source.policy.processing.retained() {
                return Err(Error::Overloaded);
            }
            log.remove();
        }
        if let Some(step) = &event.step {
            steps.insert(step.key.clone(), step.number);
        }
        log.bytes += size;
        log.sizes.push_back(size);
        log.events.push_back(event);
        source.changed.send_replace(position);
        Ok(Cursor { source: source.id, through: position })
    }

    /// Call after verifying the receiver's authority. A repeated release is harmless.
    pub fn release(&self, cursor: Cursor) -> Result<Cursor> {
        if cursor.source != self.0.id {
            return Err(Error::GenerationLost);
        }
        let mut log = self.0.log.lock();
        if cursor.through > log.end() {
            return Err(Error::Malformed);
        }
        while log.released < cursor.through {
            log.remove();
        }
        Ok(Cursor { source: self.0.id, through: log.released })
    }

    pub fn open(&self, cx: &Context) -> Result<EventFeed<E, u64>> {
        if cx.method().name != self.0.policy.method
            || cx.method().kind != rrpc_core::Kind::Events(self.0.policy.processing)
        {
            return Err(Error::Conflict);
        }
        let changed = self.0.changed.subscribe();
        let log = self.0.log.lock();
        let through = cx.minimum().unwrap_or(log.released);
        if through < log.released || through > log.end() {
            return Err(Error::GenerationLost);
        }
        let after = Cursor { source: self.0.id, through };
        let skip = usize::try_from(through - log.released).map_err(|_| Error::Lagged)?;
        let events = if cx.incremental() { Vec::new() } else { log.events.iter().skip(skip).cloned().collect() };
        let history = History { after, events };
        let tail = log.end();
        let feed = Feed::new(history, tail);
        if !cx.watching() {
            return Ok(feed);
        }
        let source = self.clone();
        let mut position = if cx.incremental() { through } else { tail };
        Ok(feed.follow(move || {
            let source = source.clone();
            let mut changed = changed.clone();
            let next = position.checked_add(1);
            position = position.saturating_add(1);
            async move {
                let n = next.ok_or(Error::GenerationLost)?;
                changed.wait_for(|tail| *tail >= n).await.map_err(|_| Error::GenerationLost)?;
                let log = source.0.log.lock();
                if n <= log.released {
                    return Err(Error::GenerationLost);
                }
                let index = usize::try_from(n - log.released - 1).map_err(|_| Error::Lagged)?;
                let value = log.events.get(index).cloned().ok_or(Error::Lagged)?;
                Ok(Change::Value { value, through: n })
            }
        }))
    }
}
