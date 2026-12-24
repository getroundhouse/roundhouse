use std::sync::Arc;
use std::time::Instant;

use crate::{Client, Error, Message, Request, Result, Task, decode, encode};

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admission<T, R> {
    Accepted(T),
    Refused(R),
}

/// How one domain maintains a complete state or live picture. A view discards
/// the entire candidate on error, even if the change has already mutated it.
/// Mutations on a clone must leave the original value intact.
pub trait Apply<U>: Clone {
    /// Check the initial value and every replacement against its delivered position.
    fn validate(&self, _through: u64) -> Result<()> {
        Ok(())
    }

    fn apply(&mut self, change: U, through: u64) -> Result<()>;

    /// Advance a position stored in the value itself, if any.
    fn progress(&mut self, _through: u64) -> Result<()> {
        Ok(())
    }
}

pub enum Change<U> {
    Value { value: U, through: u64 },
    Progress(u64),
}

pub enum Update<S, U> {
    Replace(S),
    Value(U),
    Progress,
}

pub enum Delivery {
    Replace(Vec<u8>, u64),
    Value(Vec<u8>, u64),
    Progress(u64),
}

pub type Source = Box<dyn FnMut() -> Task<'static, Delivery> + Send>;

pub type Acknowledge = Box<dyn Fn(crate::Cursor) -> Result<()> + Send + Sync>;

/// Install the receiver before capturing the initial value. The closure is polled
/// serially after the entire baseline has been sent. Report overflow as Lagged.
pub struct Feed<S, U> {
    ack: Option<Acknowledge>,
    initial: Initial<S>,
    next: Option<Box<dyn FnMut() -> Task<'static, Change<U>> + Send>>,
}

enum Initial<S> {
    Ready(S, u64),
    Deferred(Task<'static, (Vec<u8>, u64)>),
}

impl<S: Message, U: Message> Feed<S, U> {
    pub fn new(initial: S, through: u64) -> Self {
        Self { ack: None, initial: Initial::Ready(initial, through), next: None }
    }

    /// Finish admission and install the receiver before returning this feed.
    /// The runtime sends registration before polling the future. Use only on
    /// profiles whose readers understand separate registration.
    pub fn deferred(initial: impl Future<Output = Result<(S, u64)>> + Send + 'static) -> Self {
        let initial = Initial::Deferred(Box::pin(async move {
            let (value, through) = initial.await?;
            Ok((encode(value)?, through))
        }));
        Self { ack: None, initial, next: None }
    }

    #[must_use]
    pub fn follow<F, Fut>(mut self, mut next: F) -> Self
    where
        F: FnMut() -> Fut + Send + 'static,
        Fut: Future<Output = Result<Change<U>>> + Send + 'static,
    {
        self.next = Some(Box::new(move || Box::pin(next())));
        self
    }

    #[doc(hidden)]
    #[must_use]
    pub fn acknowledge(mut self, ack: Acknowledge) -> Self {
        self.ack = Some(ack);
        self
    }

    pub fn response(self) -> Result<Response> {
        let next = self.next.map(|mut source| {
            let next: Source = Box::new(move || {
                let item = source();
                Box::pin(async move {
                    match item.await? {
                        Change::Value { value, through } => Ok(Delivery::Value(encode(value)?, through)),
                        Change::Progress(n) => Ok(Delivery::Progress(n)),
                    }
                })
            });
            next
        });
        Ok(match self.initial {
            Initial::Ready(value, through) => Response::Feed { ack: self.ack, initial: encode(value)?, through, next },
            Initial::Deferred(initial) => Response::Deferred { initial, next },
        })
    }
}

pub enum Response {
    Reply(Vec<u8>),
    Pending(crate::Pending<Vec<u8>>),
    Refused(Vec<u8>),
    Feed { ack: Option<Acknowledge>, initial: Vec<u8>, through: u64, next: Option<Source> },
    Deferred { initial: Task<'static, (Vec<u8>, u64)>, next: Option<Source> },
}

/// A baseline stays obsolete once recovery starts, even if a replacement
/// arrives at the same position before the consumer finishes applying it.
pub trait Generation: Send + Sync {
    fn current(&self) -> bool;
    fn ended(&self) -> Task<'_, ()>;
}

pub trait Incoming: Send {
    /// Views require a signal that outlives the borrow of the stream.
    fn generation(&self) -> Result<Arc<dyn Generation>> {
        Err(Error::Unsupported)
    }

    /// The last delivery starts a new revision history after an authenticated redial.
    fn restarted(&self) -> bool {
        false
    }

    fn ready(&self) -> bool;
    fn next(&mut self) -> Task<'_, Delivery>;
}

pub enum Opening {
    Reply(Vec<u8>),
    Refused(Vec<u8>),
    Accepted { initial: Vec<u8>, through: u64, next: Option<Box<dyn Incoming>> },
}

#[must_use]
pub struct Watch<S, U> {
    pub initial: S,
    updates: Updates<S, U>,
}

pub struct Updates<S, U> {
    through: u64,
    next: Option<Box<dyn Incoming>>,
    marker: std::marker::PhantomData<fn() -> (S, U)>,
}

impl<S: Message, U: Message> Watch<S, U> {
    /// False during recovery or after failure. A host gates dependent calls on
    /// this signal and on applying the delivered baseline to its local state.
    pub fn ready(&self) -> bool {
        self.updates.next.as_ref().is_some_and(|stream| stream.ready())
    }

    /// Last delivered position. Advance an application visibility barrier only after applying the value.
    pub fn through(&self) -> u64 {
        self.updates.through
    }

    /// A refused recovery ends the watch with `Error::Unavailable` and leaves
    /// its position unchanged. Open again for the current typed admission result.
    pub async fn next(&mut self) -> Result<Update<S, U>> {
        self.updates.next().await
    }

    /// Move the initial value into local storage without retaining a second copy.
    pub fn into_parts(self) -> (S, Updates<S, U>) {
        (self.initial, self.updates)
    }
}

impl<S: Message, U: Message> Updates<S, U> {
    pub fn generation(&self) -> Result<Arc<dyn Generation>> {
        self.next.as_ref().ok_or(Error::Disconnected)?.generation()
    }

    pub fn through(&self) -> u64 {
        self.through
    }

    pub async fn next(&mut self) -> Result<Update<S, U>> {
        let item = self.next.as_mut().ok_or(Error::Disconnected)?.next().await;
        let result = item.and_then(|delivery| self.apply(delivery));
        if result.is_err() {
            self.next = None;
        }
        result
    }

    fn apply(&mut self, item: Delivery) -> Result<Update<S, U>> {
        let (update, through) = match item {
            Delivery::Replace(bytes, n) => (Update::Replace(decode(&bytes)?), n),
            Delivery::Value(bytes, n) => (Update::Value(decode(&bytes)?), n),
            Delivery::Progress(n) => (Update::Progress, n),
        };
        if through < self.through
            && !(matches!(update, Update::Replace(_)) && self.next.as_ref().is_some_and(|stream| stream.restarted()))
        {
            return Err(Error::Lagged);
        }
        self.through = through;
        Ok(update)
    }
}

type Signature<S, U, R> = std::marker::PhantomData<fn() -> (S, U, R)>;

#[must_use]
pub struct AdmittedRead<S, U, R, const WATCH: bool = true> {
    pub(crate) client: Client,
    pub(crate) request: Result<Request>,
    marker: Signature<S, U, R>,
}

impl<S: Message, U: Message, R: Message, const WATCH: bool> AdmittedRead<S, U, R, WATCH> {
    pub fn new(client: Client, request: Result<Request>) -> Self {
        Self { client, request, marker: std::marker::PhantomData }
    }

    pub fn at_least(mut self, revision: u64) -> Self {
        if let Ok(r) = &mut self.request {
            r.minimum = Some(revision.max(r.minimum.unwrap_or_default()));
        }
        self
    }

    pub fn until(mut self, deadline: Instant) -> Self {
        if let Ok(r) = &mut self.request {
            r.deadline = Some(r.deadline.map_or(deadline, |d| d.min(deadline)));
        }
        self
    }

    pub(crate) async fn baseline(self) -> Result<Admission<(S, u64), R>> {
        match self.client.link.exchange(self.request?).await? {
            Opening::Accepted { initial, through, .. } => Ok(Admission::Accepted((decode(&initial)?, through))),
            Opening::Refused(bytes) => Ok(Admission::Refused(decode(&bytes)?)),
            Opening::Reply(_) => Err(Error::Malformed),
        }
    }

    pub async fn snapshot(self) -> Result<Admission<S, R>> {
        Ok(match self.baseline().await? {
            Admission::Accepted((value, _)) => Admission::Accepted(value),
            Admission::Refused(r) => Admission::Refused(r),
        })
    }
}

impl<S: Message, U: Message, R: Message> AdmittedRead<S, U, R> {
    pub async fn watch(self) -> Result<Admission<Watch<S, U>, R>> {
        let mut request = self.request?;
        request.watching = true;
        match self.client.link.exchange(request).await? {
            Opening::Accepted { initial, through, next: Some(next) } => Ok(Admission::Accepted(Watch {
                initial: decode(&initial)?,
                updates: Updates { through, next: Some(next), marker: std::marker::PhantomData },
            })),
            Opening::Refused(bytes) => Ok(Admission::Refused(decode(&bytes)?)),
            Opening::Reply(_) | Opening::Accepted { next: None, .. } => Err(Error::Malformed),
        }
    }
}

#[must_use]
pub struct Read<S, U, const WATCH: bool = true>(AdmittedRead<S, U, (), WATCH>);

impl<S: Message, U: Message, const WATCH: bool> Clone for Read<S, U, WATCH> {
    fn clone(&self) -> Self {
        Self::new(self.0.client.clone(), self.0.request.clone())
    }
}

impl<S: Message, U: Message, const WATCH: bool> Read<S, U, WATCH> {
    #[doc(hidden)]
    pub fn views<V: Send + Sync + 'static>(&self) -> Result<Arc<V>> {
        let owner = self.0.client.views.as_ref().ok_or(Error::Unsupported)?;
        owner.upgrade().ok_or(Error::Disconnected)?.downcast().map_err(|_| Error::Unsupported)
    }

    pub fn new(client: Client, request: Result<Request>) -> Self {
        Self(AdmittedRead::new(client, request))
    }

    pub fn at_least(self, revision: u64) -> Self {
        Self(self.0.at_least(revision))
    }

    pub fn until(self, deadline: Instant) -> Self {
        Self(self.0.until(deadline))
    }

    pub async fn snapshot(self) -> Result<S> {
        match self.0.snapshot().await? {
            Admission::Accepted(value) => Ok(value),
            Admission::Refused(()) => Err(Error::Malformed),
        }
    }
}

impl<S: Message, U: Message> Read<S, U> {
    #[doc(hidden)]
    pub fn matches(&self, client: &Client, request: &Request) -> bool {
        self.0.client.same_session(client) && self.0.request.as_ref().is_ok_and(|other| other.same_read(request))
    }

    #[doc(hidden)]
    pub fn into_request(self, client: &Client) -> Result<Request> {
        if !self.0.client.same_session(client) {
            return Err(Error::Unauthorized);
        }
        self.0.request
    }

    pub async fn watch(self) -> Result<Watch<S, U>> {
        match self.0.watch().await? {
            Admission::Accepted(value) => Ok(value),
            Admission::Refused(()) => Err(Error::Malformed),
        }
    }
}
