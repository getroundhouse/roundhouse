use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use crate::{
    Admission, AdmittedProcessing, AdmittedRead, Client, Cursor, Error, Event, EventPolicy, Feed, History, Message,
    Request, Result, Update, Watch,
};

pub type EventFeed<E, P> = Feed<History<E, P>, Event<E, P>>;

pub struct EventRead<E, P, R = ()> {
    pub(crate) policy: Arc<EventPolicy<E>>,
    pub(crate) read: AdmittedRead<History<E, P>, Event<E, P>, R>,
    pub(crate) cursor: Option<Cursor>,
}

impl<E: Message, P: Message + Copy + Into<u64>, R: Message> EventRead<E, P, R> {
    pub fn new(client: Client, request: Result<Request>, policy: EventPolicy<E>) -> Self {
        Self { policy: Arc::new(policy), read: AdmittedRead::new(client, request), cursor: None }
    }

    #[must_use]
    pub fn after(mut self, cursor: Cursor) -> Self {
        self.read = self.read.at_least(cursor.through);
        self.cursor = Some(cursor);
        self
    }

    #[must_use]
    pub fn until(mut self, deadline: Instant) -> Self {
        self.read = self.read.until(deadline);
        self
    }

    pub async fn try_snapshot(self) -> Result<Admission<History<E, P>, R>> {
        match self.read.baseline().await? {
            Admission::Accepted((history, through)) => {
                if validate(self.cursor, &history, &self.policy)?.through != through {
                    return Err(Error::Lagged);
                }
                Ok(Admission::Accepted(history))
            }
            Admission::Refused(r) => Ok(Admission::Refused(r)),
        }
    }

    pub async fn try_watch(self) -> Result<Admission<EventWatch<E, P>, R>> {
        match self.read.watch().await? {
            Admission::Accepted(watch) => {
                let end = validate(self.cursor, &watch.initial, &self.policy)?;
                if end.through != watch.through() {
                    return Err(Error::Lagged);
                }
                let cursor = watch.initial.after;
                Ok(Admission::Accepted(EventWatch {
                    policy: self.policy,
                    cursor,
                    watch: Some(watch),
                    pending: VecDeque::new(),
                }))
            }
            Admission::Refused(reason) => Ok(Admission::Refused(reason)),
        }
    }
}

impl<E: Message, P: Message + Copy + Into<u64>> EventRead<E, P> {
    pub async fn snapshot(self) -> Result<History<E, P>> {
        let Admission::Accepted(value) = self.try_snapshot().await? else {
            return Err(Error::Malformed);
        };
        Ok(value)
    }

    pub async fn watch(self) -> Result<EventWatch<E, P>> {
        let Admission::Accepted(value) = self.try_watch().await? else {
            return Err(Error::Malformed);
        };
        Ok(value)
    }
}

fn validate<E, P: Copy + Into<u64>>(
    cursor: Option<Cursor>,
    history: &History<E, P>,
    policy: &EventPolicy<E>,
) -> Result<Cursor> {
    for event in &history.events {
        policy.validate(event)?;
    }
    if let Some(expected) = cursor {
        if expected.source != history.after.source {
            return Err(Error::GenerationLost);
        }
        if expected.through != history.after.through {
            return Err(Error::Lagged);
        }
    }
    history.end()
}

/// The initial history ends at opening. Later events and replayed events share
/// one contiguous cursor. Reading never commits effects or releases retention.
pub struct EventWatch<E, P> {
    policy: Arc<EventPolicy<E>>,
    cursor: Cursor,
    watch: Option<Watch<History<E, P>, Event<E, P>>>,
    pending: VecDeque<Event<E, P>>,
}

impl<E: Message, P: Message + Copy + Into<u64>> EventWatch<E, P> {
    pub fn ready(&self) -> bool {
        self.watch.as_ref().is_some_and(Watch::ready)
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    pub async fn next(&mut self) -> Result<Event<E, P>> {
        let result = self.receive().await;
        if result.is_err() {
            self.watch = None;
        }
        result
    }

    async fn receive(&mut self) -> Result<Event<E, P>> {
        let watch = self.watch.as_mut().ok_or(Error::Disconnected)?;
        if !watch.initial.events.is_empty() {
            self.pending = std::mem::take(&mut watch.initial.events).into();
        }
        loop {
            if let Some(event) = self.pending.pop_front() {
                self.cursor = self.cursor.advance(event.source, event.position.into())?;
                return Ok(event);
            }
            match watch.next().await? {
                Update::Replace(history) => {
                    let end = validate(Some(self.cursor), &history, &self.policy)?;
                    if end.through != watch.through() {
                        return Err(Error::Lagged);
                    }
                    self.pending = history.events.into();
                }
                Update::Value(event) => {
                    self.policy.validate(&event)?;
                    if event.position.into() != watch.through() {
                        return Err(Error::Lagged);
                    }
                    self.pending.push_back(event);
                }
                Update::Progress => return Err(Error::Malformed),
            }
        }
    }
}

pub struct AdmittedEvents<E, P, R>(EventRead<E, P, R>);

impl<E: Message, P: Message + Copy + Into<u64>, R: Message> AdmittedEvents<E, P, R> {
    pub fn new(client: Client, request: Result<Request>, policy: EventPolicy<E>) -> Self {
        Self(EventRead::new(client, request, policy))
    }

    #[must_use]
    pub fn after(self, cursor: Cursor) -> Self {
        Self(self.0.after(cursor))
    }

    #[must_use]
    pub fn until(self, deadline: Instant) -> Self {
        Self(self.0.until(deadline))
    }

    pub fn process_with<F, Fut>(self, commit: F) -> AdmittedProcessing<E, P, R>
    where
        F: Fn(Event<E, P>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Cursor>> + Send + 'static,
    {
        AdmittedProcessing(self.0.process_with(commit))
    }

    pub async fn snapshot(self) -> Result<Admission<History<E, P>, R>> {
        self.0.try_snapshot().await
    }

    pub async fn watch(self) -> Result<Admission<EventWatch<E, P>, R>> {
        self.0.try_watch().await
    }
}
