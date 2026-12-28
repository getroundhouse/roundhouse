use std::sync::{Arc, OnceLock};

use crate::{
    Admission, Cursor, Delivery, Error, Event, EventRead, History, Incoming, Message, Opening, Result, Task, decode,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProcessingError {
    #[error(transparent)]
    Exchange(#[from] Error),
    #[error("handler failed at {cursor:?}: {cause}")]
    Handler {
        cursor: Cursor,
        #[source]
        cause: Error,
    },
}

type Failure = Arc<OnceLock<ProcessingError>>;
type Outcome<T> = std::result::Result<T, ProcessingError>;

#[derive(Clone)]
pub struct Processor {
    pub cursor: Option<Cursor>,
    /// The publisher's last position when it served the latest open.
    pub tail: Option<u64>,
    pub begin: fn(&[u8]) -> Result<Cursor>,
    pub commit: Arc<dyn Fn(Vec<u8>, Cursor, u64) -> Task<'static, ()> + Send + Sync>,
}

impl Processor {
    pub fn caught_up(&self) -> bool {
        self.cursor.zip(self.tail).is_some_and(|(cursor, tail)| cursor.through >= tail)
    }
}

pub struct ProcessingRead<E, P, R = ()> {
    pub(crate) reader: EventRead<E, P, R>,
    pub(crate) processor: Processor,
    failure: Failure,
}

pub struct AdmittedProcessing<E, P, R>(pub(crate) ProcessingRead<E, P, R>);

/// Opens at the validated starting cursor. The handler processes queued and live events in order.
pub struct ProcessedWatch {
    cursor: Cursor,
    failure: Failure,
    incoming: Box<dyn Incoming>,
}

impl ProcessedWatch {
    /// The watch is established on the current connection. It may still have work queued.
    pub fn ready(&self) -> bool {
        self.incoming.ready()
    }

    /// The watch is ready and has processed every event published before it opened on this connection. True at once
    /// if none were waiting. Later events leave it true. Reopening clears it and waits for the events published by
    /// then.
    ///
    /// `next()` returns each time an open watch catches up, but not when a disconnect clears this. Read it for each
    /// decision that depends on it.
    pub fn caught_up(&self) -> bool {
        self.incoming.caught_up()
    }

    /// The starting cursor or the last progress observed through `next()`.
    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    /// Progress can coalesce. A handler error ends the watch, even on the first queued event. Dropping the future
    /// loses no progress.
    pub async fn next(&mut self) -> Outcome<Cursor> {
        let n = match self.incoming.next().await.map_err(|e| self.failure.get().copied().unwrap_or(e.into()))? {
            Delivery::Replace(_, through) | Delivery::Progress(through) => through,
            Delivery::Value(_, _) => return Err(Error::Malformed.into()),
        };
        if n < self.cursor.through {
            return Err(Error::Lagged.into());
        }
        self.cursor.through = n;
        Ok(self.cursor)
    }
}

impl<E: Message, P: Message + Copy + Into<u64>, R: Message> EventRead<E, P, R> {
    pub fn process_with<F, Fut>(self, commit: F) -> ProcessingRead<E, P, R>
    where
        F: Fn(Event<E, P>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        let policy = self.policy;
        let commit = Arc::new(commit);
        let failure = Arc::new(OnceLock::new());
        let failed = failure.clone();
        let processor = Processor {
            cursor: self.cursor,
            tail: None,
            begin: |bytes| {
                let history: History<E, P> = decode(bytes)?;
                if !history.events.is_empty() {
                    return Err(Error::Malformed);
                }
                Ok(history.after)
            },
            commit: Arc::new(move |bytes, current, n| {
                let commit = commit.clone();
                let failed = failed.clone();

                Box::pin(async move {
                    let event: Event<E, P> = decode(&bytes)?;
                    policy.validate(&event)?;
                    if current.source != event.source {
                        return Err(Error::GenerationLost);
                    }
                    if n == 0 || n != event.position.into() {
                        return Err(Error::Lagged);
                    }
                    if n <= current.through && policy.processing.deduplicated() {
                        return Ok(());
                    }
                    let expected = event.cursor();
                    commit(event).await.map_err(|cause| {
                        let _ = failed.set(ProcessingError::Handler { cursor: expected, cause });
                        Error::Internal
                    })
                })
            }),
        };
        ProcessingRead { reader: self, processor, failure }
    }
}

impl<E, P, R: Message> ProcessingRead<E, P, R> {
    async fn open(self) -> Outcome<Admission<ProcessedWatch, R>> {
        let read = self.reader.read;
        let mut request = read.request?;
        let failure = self.failure;
        request.processing = Some(self.processor);
        request.watching = true;
        match read.client.link.exchange(request).await? {
            Opening::Accepted { initial, through, next: Some(incoming) } => {
                let cursor: Cursor = decode(&initial)?;
                if cursor.through != through {
                    return Err(Error::Lagged.into());
                }
                Ok(Admission::Accepted(ProcessedWatch { cursor, failure, incoming }))
            }
            Opening::Refused(bytes) => Ok(Admission::Refused(decode(&bytes)?)),
            Opening::Reply(_) | Opening::Accepted { next: None, .. } => Err(Error::Malformed.into()),
        }
    }
}

impl<E, P> ProcessingRead<E, P> {
    pub async fn watch(self) -> Outcome<ProcessedWatch> {
        let Admission::Accepted(watch) = self.open().await? else {
            return Err(Error::Malformed.into());
        };
        Ok(watch)
    }
}

impl<E, P, R: Message> AdmittedProcessing<E, P, R> {
    pub async fn watch(self) -> Outcome<Admission<ProcessedWatch, R>> {
        self.0.open().await
    }
}
