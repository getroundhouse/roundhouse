use std::sync::Arc;

use crate::{
    Admission, Cursor, Delivery, Error, Event, EventPolicy, EventRead, History, Incoming, Message, Opening, Result,
    Task, decode,
};

/// The callback returns the durable contiguous cursor after committing the local
/// transaction. Delivery alone cannot advance this cursor.
#[derive(Clone)]
pub struct Processor {
    pub cursor: Option<Cursor>,
    pub target: Option<u64>,
    pub begin: fn(&[u8]) -> Result<Cursor>,
    pub commit: Arc<dyn Fn(Vec<u8>, Cursor) -> Task<'static, Cursor> + Send + Sync>,
}

pub struct ProcessingRead<E, P, R = ()> {
    pub(crate) reader: EventRead<E, P, R>,
    pub(crate) processor: Processor,
}

pub struct AdmittedProcessing<E, P, R>(pub(crate) ProcessingRead<E, P, R>);

pub struct ProcessedWatch {
    cursor: Cursor,
    incoming: Box<dyn Incoming>,
}

impl ProcessedWatch {
    pub fn ready(&self) -> bool {
        self.incoming.ready()
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    pub async fn next(&mut self) -> Result<Cursor> {
        let n = match self.incoming.next().await? {
            Delivery::Replace(_, through) | Delivery::Progress(through) => through,
            Delivery::Value(_, _) => return Err(Error::Malformed),
        };
        if n < self.cursor.through {
            return Err(Error::Lagged);
        }
        self.cursor.through = n;
        Ok(self.cursor)
    }
}

impl<E: Message, P: Message + Copy + Into<u64>, R: Message> EventRead<E, P, R> {
    pub fn process_with<F, Fut>(self, commit: F) -> ProcessingRead<E, P, R>
    where
        F: Fn(Event<E, P>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Cursor>> + Send + 'static,
    {
        let policy = self.policy.clone();
        let commit = Arc::new(commit);
        let processor = Processor {
            cursor: self.cursor,
            target: None,
            begin: |bytes| {
                let history: History<E, P> = decode(bytes)?;
                if !history.events.is_empty() {
                    return Err(Error::Malformed);
                }
                Ok(history.after)
            },
            commit: Arc::new(move |bytes, expected| {
                let commit = commit.clone();
                let policy = policy.clone();
                Box::pin(async move {
                    let event: Event<E, P> = decode(&bytes)?;
                    policy.validate(&event)?;
                    if expected.source != event.source {
                        return Err(Error::GenerationLost);
                    }
                    if expected.through != event.position.into() {
                        return Err(Error::Lagged);
                    }
                    let durable = commit(event).await?;
                    if durable.source != expected.source || durable.through < expected.through {
                        return Err(Error::Lagged);
                    }
                    // Closing an earlier gap can commit past this item. Inspect every
                    // intervening delivery before advancing the watch through it.
                    Ok(expected)
                })
            }),
        };
        ProcessingRead { reader: self, processor }
    }
}

impl<E, P, R: Message> ProcessingRead<E, P, R> {
    async fn open(self) -> Result<Admission<ProcessedWatch, R>> {
        let read = self.reader.read;
        let mut request = read.request?;
        request.processing = Some(self.processor);
        request.watching = true;
        match read.client.link.exchange(request).await? {
            Opening::Accepted { initial, through, next: Some(incoming) } => {
                let cursor: Cursor = decode(&initial)?;
                if cursor.through != through {
                    return Err(Error::Lagged);
                }
                Ok(Admission::Accepted(ProcessedWatch { cursor, incoming }))
            }
            Opening::Refused(bytes) => Ok(Admission::Refused(decode(&bytes)?)),
            Opening::Reply(_) | Opening::Accepted { next: None, .. } => Err(Error::Malformed),
        }
    }
}

impl<E, P> ProcessingRead<E, P> {
    pub async fn watch(self) -> Result<ProcessedWatch> {
        let Admission::Accepted(watch) = self.open().await? else {
            return Err(Error::Malformed);
        };
        Ok(watch)
    }
}

impl<E, P, R: Message> AdmittedProcessing<E, P, R> {
    pub async fn watch(self) -> Result<Admission<ProcessedWatch, R>> {
        self.0.open().await
    }
}

impl<E> EventPolicy<E> {
    pub fn validate<P>(&self, event: &Event<E, P>) -> Result<()> {
        let expected = self.ordering.map(|key| key(&event.value)).transpose()?;
        if event.method != self.method
            || event.step.as_ref().map(|s| &s.key) != expected.as_ref()
            || event.step.as_ref().is_some_and(|s| s.number == 0)
        {
            return Err(Error::Malformed);
        }
        Ok(())
    }
}
