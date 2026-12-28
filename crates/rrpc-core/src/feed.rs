use std::marker::PhantomData;

use crate::{Change, Delivery, Message, Result, Task, encode};

pub type Acknowledge = Box<dyn Fn(crate::Cursor) -> Result<()> + Send + Sync>;

/// A feed owns its source. Each read borrows it until the update is ready or the client leaves.
pub trait FeedSource<U>: Send + 'static {
    fn next(&mut self) -> impl Future<Output = Result<Change<U>>> + Send;
}

impl<U, F, Fut> FeedSource<U> for F
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = Result<Change<U>>> + Send + 'static,
{
    fn next(&mut self) -> impl Future<Output = Result<Change<U>>> + Send {
        self()
    }
}

pub type Source = Box<dyn Outgoing>;

/// The runtime reads the encoded changes one at a time.
pub trait Outgoing: Send {
    fn next(&mut self) -> Task<'_, Delivery>;
}

struct Encoded<T, U>(T, PhantomData<fn() -> U>);

impl<T: FeedSource<U>, U: Message> Outgoing for Encoded<T, U> {
    fn next(&mut self) -> Task<'_, Delivery> {
        let item = self.0.next();
        Box::pin(async move {
            match item.await? {
                Change::Value { value, through } => Ok(Delivery::Value(encode(value)?, through)),
                Change::Progress(n) => Ok(Delivery::Progress(n)),
            }
        })
    }
}

fn encoded<U: Message>(source: impl FeedSource<U>) -> Source {
    Box::new(Encoded(source, PhantomData))
}

impl Default for Source {
    /// A watch with a fixed snapshot stays open until the client leaves.
    fn default() -> Self {
        encoded::<()>(std::future::pending)
    }
}

type Baseline = (Vec<u8>, u64, Option<Source>);

/// Install the receiver before capturing the initial value. Reads start after the entire baseline has been sent.
/// Report overflow as Lagged.
pub struct Feed<S, U> {
    ack: Option<Acknowledge>,
    initial: Initial<S>,
    update: PhantomData<fn() -> U>,
}

enum Initial<S> {
    Ready(S, u64, Option<Source>),
    Deferred(Task<'static, Baseline>),
}

impl<S: Message, U: Message> Feed<S, U> {
    pub fn new(initial: S, through: u64) -> Self {
        Self { ack: None, initial: Initial::Ready(initial, through, None), update: PhantomData }
    }

    /// Finish admission and install the receiver before returning this feed.
    /// The runtime sends registration before polling the future.
    pub fn deferred(initial: impl Future<Output = Result<(S, u64)>> + Send + 'static) -> Self {
        Self::register(async move {
            let (value, through) = initial.await?;
            Ok((encode(value)?, through, None))
        })
    }

    /// A deferred scan can leave its receiver positioned just past the snapshot.
    pub fn deferred_with<T: FeedSource<U>>(
        initial: impl Future<Output = Result<(S, u64, T)>> + Send + 'static,
    ) -> Self {
        Self::register(async move {
            let (value, through, source) = initial.await?;
            Ok((encode(value)?, through, Some(encoded(source))))
        })
    }

    fn register(initial: impl Future<Output = Result<Baseline>> + Send + 'static) -> Self {
        Self { ack: None, initial: Initial::Deferred(Box::pin(initial)), update: PhantomData }
    }

    #[must_use]
    pub fn follow(mut self, source: impl FeedSource<U>) -> Self {
        let next = Some(encoded(source));
        self.initial = match self.initial {
            Initial::Ready(value, through, _) => Initial::Ready(value, through, next),
            Initial::Deferred(initial) => Initial::Deferred(Box::pin(async move {
                let (value, through, _) = initial.await?;
                Ok((value, through, next))
            })),
        };
        self
    }

    #[doc(hidden)]
    #[must_use]
    pub fn acknowledge(mut self, ack: Acknowledge) -> Self {
        self.ack = Some(ack);
        self
    }

    /// Also hears of each position the reader finishes processing, once the source has let go of it. Only a feed of
    /// retained events has any.
    #[must_use]
    pub fn on_processed(mut self, heard: impl Fn(crate::Cursor) + Send + Sync + 'static) -> Self {
        self.ack = self.ack.map(|ack| -> Acknowledge {
            Box::new(move |cursor| {
                ack(cursor)?;
                heard(cursor);
                Ok(())
            })
        });
        self
    }

    pub fn response(self) -> Result<Response> {
        Ok(match self.initial {
            Initial::Ready(value, through, next) => {
                Response::Feed { ack: self.ack, initial: encode(value)?, through, next }
            }
            Initial::Deferred(initial) => Response::Deferred { initial },
        })
    }
}

pub enum Response {
    Reply(Vec<u8>),
    Pending(crate::Pending<Vec<u8>>),
    Refused(Vec<u8>),
    Feed { ack: Option<Acknowledge>, initial: Vec<u8>, through: u64, next: Option<Source> },
    Deferred { initial: Task<'static, Baseline> },
}
