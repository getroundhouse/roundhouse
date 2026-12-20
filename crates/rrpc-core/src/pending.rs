use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::Instant;

use crate::{Error, Result, Task};

/// An admitted call. Dropping this handle gives up the answer. The link still drives the exchange.
#[must_use]
pub struct Pending<T> {
    deadline: Instant,
    result: Task<'static, T>,
}

impl<T> Pending<T> {
    /// The link owns the work and its timer. The task receives its result.
    pub fn new(deadline: Instant, result: Task<'static, T>) -> Self {
        Self { deadline, result }
    }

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

    pub(crate) fn map<U>(self, f: impl FnOnce(T) -> Result<U> + Send + 'static) -> Pending<U>
    where
        T: 'static,
    {
        Pending::new(self.deadline, Box::pin(async move { f(self.await?) }))
    }
}

impl<T> Future for Pending<T> {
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
