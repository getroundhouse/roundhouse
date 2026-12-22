use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::Instant;

use crate::call::{Caller, Connection};
use crate::{Error, Message, Result, Task, decode};

/// The caller can cancel an independent query by dropping this handle. Ordered calls already
/// sent on a shared stream keep consuming their replies so sibling calls stay intact.
pub type PendingQuery<T> = Pending<T, Caller>;

/// The connection drives the command to a reply, failure, timeout or disconnect
/// even if the observer drops this handle.
pub type CommandReply<T> = Pending<T, Connection>;

/// Links use `Pending<T>`. Generated calls carry their owner through admission.
#[must_use]
pub struct Pending<T, Owner = ()> {
    deadline: Instant,
    result: Task<'static, T>,
    owner: PhantomData<fn() -> Owner>,
}

impl<T> Pending<T> {
    /// The link owns the work and its timer. The task receives its result.
    pub fn new(deadline: Instant, result: Task<'static, T>) -> Self {
        Self { deadline, result, owner: PhantomData }
    }
}

impl Pending<Vec<u8>> {
    pub(crate) fn decode<T: Message, Owner>(self) -> Pending<T, Owner> {
        let Self { deadline, result, .. } = self;
        Pending { deadline, result, owner: PhantomData }.map(|reply| decode(&reply?))
    }
}

impl<T: 'static, Owner> Pending<T, Owner> {
    /// The answer to a call that was never sent.
    pub fn failed(error: Error) -> Self
    where
        T: Send,
    {
        Self { deadline: Instant::now(), result: Box::pin(std::future::ready(Err(error))), owner: PhantomData }
    }

    /// Runs `change` as the caller takes the result, and never if they drop the reply first.
    pub fn map<U>(self, change: impl FnOnce(Result<T>) -> Result<U> + Send + 'static) -> Pending<U, Owner> {
        let Self { deadline, result, .. } = self;
        Pending { deadline, result: Box::pin(async move { change(result.await) }), owner: PhantomData }
    }
}

impl<T, Owner> Pending<T, Owner> {
    /// Block a dedicated consumer thread, never the executor or UI thread.
    pub fn wait(mut self) -> Result<T> {
        let waker = Waker::from(Arc::new(Waiting(thread::current())));
        let mut cx = Context::from_waker(&waker);
        loop {
            if let Poll::Ready(result) = self.result.as_mut().poll(&mut cx) {
                return result;
            }
            let left = self.deadline.checked_duration_since(Instant::now()).ok_or(Error::Timeout)?;
            thread::park_timeout(left);
        }
    }
}

impl<T, Owner> Future for Pending<T, Owner> {
    type Output = Result<T>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.result.as_mut().poll(cx)
    }
}

struct Waiting(Thread);

impl Wake for Waiting {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}
