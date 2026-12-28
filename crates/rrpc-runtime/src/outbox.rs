use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use rrpc_core::{
    Change, Context, Cursor, Error, Event, EventFeed, Feed, History, Message, Result, SourceId, Topic, decode, encode,
};
use tokio::sync::watch;
use uuid::Uuid;

use crate::Limits;

type Key = (&'static str, Vec<u8>);

/// One authorized peer. Keep this across dials and pass a clone to each new router.
/// The byte budget applies separately to each method and argument tuple.
#[derive(Clone)]
pub struct Publishers {
    streams: Arc<Mutex<HashMap<Key, Arc<Stream>>>>,
    max_bytes: usize,
    frame_bytes: usize,
}

struct Stream {
    id: SourceId,
    retained: bool,
    log: Mutex<Log>,
    changed: watch::Sender<u64>,
    released: watch::Sender<u64>,
}

#[derive(Default)]
struct Log {
    first: u64,
    events: VecDeque<Vec<u8>>,
    bytes: usize,
}

impl Log {
    fn end(&self) -> u64 {
        self.first + self.events.len() as u64
    }

    fn remove(&mut self) {
        if let Some(event) = self.events.pop_front() {
            self.bytes -= event.len();
            self.first += 1;
        }
    }
}

impl Publishers {
    /// Use a frame limit supported by every transport attached to the peer.
    pub fn new(max_bytes: usize, limits: Limits) -> Self {
        Self { streams: Arc::default(), max_bytes, frame_bytes: limits.frame_bytes }
    }

    fn stream<E, P>(&self, topic: Topic<E, P>) -> Result<(Key, Arc<Stream>)> {
        let key = (topic.policy.method, topic.arguments?);
        let retained = topic.policy.processing.retained();
        let mut streams = self.streams.lock();
        if let Some(stream) = streams.get(&key) {
            if stream.retained != retained {
                return Err(Error::Conflict);
            }
            return Ok((key, stream.clone()));
        }
        let stream = Arc::new(Stream {
            id: SourceId { source: *Uuid::new_v4().as_bytes(), generation: *Uuid::new_v4().as_bytes() },
            retained,
            log: Mutex::default(),
            changed: watch::channel(0).0,
            released: watch::channel(0).0,
        });
        streams.insert(key.clone(), stream.clone());
        Ok((key, stream))
    }

    /// End a topic when its owner goes away. Stop publishing before retiring it.
    /// Retained history must be acknowledged first. Reusing the key starts a new generation.
    pub fn retire<E, P>(&self, topic: Topic<E, P>) -> Result<()> {
        let key = (topic.policy.method, topic.arguments?);
        let mut streams = self.streams.lock();
        let Some(stream) = streams.get(&key) else { return Ok(()) };
        if stream.retained && *stream.released.borrow() < *stream.changed.borrow() {
            return Err(Error::Conflict);
        }
        streams.remove(&key);
        Ok(())
    }

    pub fn publish<E: Message, P: Message + From<u64>>(&self, topic: Topic<E, P>, value: E) -> Result<Cursor> {
        self.publish_reserving(topic, value, 0)
    }

    /// Leave room in the same log for a final outcome even if the reader stops acknowledging events.
    pub fn publish_reserving<E: Message, P: Message + From<u64>>(
        &self,
        topic: Topic<E, P>,
        value: E,
        reserve: usize,
    ) -> Result<Cursor> {
        let method = topic.policy.method;
        let (key, stream) = self.stream(topic)?;
        let mut log = stream.log.lock();
        let position = log.end().checked_add(1).ok_or(Error::Overloaded)?;
        let event = Event { method: method.into(), source: stream.id, position: P::from(position), value };
        let bytes = encode(event)?;
        let budget = self.max_bytes.saturating_sub(reserve);
        if bytes.len() > budget {
            return Err(Error::TooLarge);
        }
        crate::frame::bounded(crate::frame::Frame::Value(bytes.clone(), position), self.frame_bytes)?;
        while bytes.len() > budget.saturating_sub(log.bytes) {
            if stream.retained {
                return Err(Error::Overloaded);
            }
            log.remove();
        }
        // Publish atomically with respect to flush and retirement. Encoding can race a new generation.
        let streams = self.streams.lock();
        if !streams.get(&key).is_some_and(|current| Arc::ptr_eq(current, &stream)) {
            return Err(Error::GenerationLost);
        }
        log.bytes += bytes.len();
        log.events.push_back(bytes);
        stream.changed.send_replace(position);
        Ok(Cursor { source: stream.id, through: position })
    }

    /// Capture all targets before waiting. A disconnected peer can delay this indefinitely.
    pub async fn flush(&self) -> Result<()> {
        let targets: Vec<_> = self
            .streams
            .lock()
            .values()
            .filter(|s| s.retained)
            .map(|s| (s.released.subscribe(), *s.changed.borrow()))
            .collect();
        for (mut released, end) in targets {
            released.wait_for(|n| *n >= end).await.map_err(|_| Error::GenerationLost)?;
        }
        Ok(())
    }

    /// Whether this is still the last event and the reader will receive it from retained history.
    pub fn replays_tail<E, P>(&self, topic: Topic<E, P>, cx: &Context, cursor: Cursor) -> Result<bool> {
        let (_, stream) = self.stream(topic)?;
        let log = stream.log.lock();
        let after = cx.minimum().unwrap_or(log.first).max(log.first);
        Ok(cursor.source == stream.id && after < cursor.through && cursor.through == log.end())
    }

    /// Authorize processing before opening. A processing watch can release this stream's history.
    pub fn open<E: Message, P: Message>(&self, topic: Topic<E, P>, cx: &Context) -> Result<EventFeed<E, P>> {
        if cx.method().name != topic.policy.method
            || cx.method().kind != rrpc_core::Kind::Events(topic.policy.processing)
        {
            return Err(Error::Conflict);
        }
        let (_, stream) = self.stream(topic)?;
        let changed = stream.changed.subscribe();
        let log = stream.log.lock();
        let mut through = cx.minimum().unwrap_or(log.first);
        if cx.incremental() && !stream.retained {
            through = through.max(log.first);
        }
        if through < log.first || through > log.end() {
            return Err(Error::GenerationLost);
        }
        let after = Cursor { source: stream.id, through };
        let skip = usize::try_from(through - log.first).map_err(|_| Error::Lagged)?;
        let events = if cx.incremental() {
            Vec::new()
        } else {
            log.events.iter().skip(skip).map(|bytes| decode(bytes)).collect::<Result<_>>()?
        };
        let tail = log.end();
        drop(log);
        let mut feed = Feed::new(History { after, events }, tail);
        if !cx.watching() {
            return Ok(feed);
        }
        // A watch must not keep a retired log or its change sender alive.
        let source = Arc::downgrade(&stream);
        if cx.incremental() && stream.retained {
            let owner = source.clone();
            feed =
                feed.acknowledge(Box::new(move |cursor| owner.upgrade().ok_or(Error::GenerationLost)?.release(cursor)));
        }
        let position = if cx.incremental() { through } else { tail };
        Ok(feed.follow(Events { source, changed, position }))
    }
}

struct Events {
    source: Weak<Stream>,
    changed: watch::Receiver<u64>,
    position: u64,
}

impl<E: Message, P: Message> rrpc_core::FeedSource<Event<E, P>> for Events {
    async fn next(&mut self) -> Result<Change<Event<E, P>>> {
        let n = self.position.checked_add(1).ok_or(Error::GenerationLost)?;
        self.changed.wait_for(|tail| *tail >= n).await.map_err(|_| Error::GenerationLost)?;
        let source = self.source.upgrade().ok_or(Error::GenerationLost)?;
        let log = source.log.lock();
        if n <= log.first {
            return Err(if source.retained { Error::GenerationLost } else { Error::Lagged });
        }
        let index = usize::try_from(n - log.first - 1).map_err(|_| Error::Lagged)?;
        let value = decode(log.events.get(index).ok_or(Error::Lagged)?)?;
        self.position = n;
        Ok(Change::Value { value, through: n })
    }
}

impl Stream {
    fn release(&self, cursor: Cursor) -> Result<()> {
        if cursor.source != self.id {
            return Err(Error::GenerationLost);
        }
        let mut log = self.log.lock();
        if cursor.through > log.end() {
            return Err(Error::Malformed);
        }
        while log.first < cursor.through {
            log.remove();
        }
        self.released.send_replace(log.first);
        Ok(())
    }
}
