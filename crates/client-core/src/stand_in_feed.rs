use std::sync::Arc;

use rrpc::{Delivery, Error, Generation, Incoming, Result, Task};

struct Current;

impl Generation for Current {
    fn current(&self) -> bool {
        true
    }

    fn ended(&self) -> Task<'_, ()> {
        Box::pin(std::future::pending())
    }
}

/// What a subscription is sent after it opens.
pub struct Feed(pub flume::Receiver<Result<Delivery>>);

impl Incoming for Feed {
    fn generation(&self) -> Result<Arc<dyn Generation>> {
        Ok(Arc::new(Current))
    }

    fn ready(&self) -> bool {
        true
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(async { self.0.recv_async().await.unwrap_or(Err(Error::Disconnected)) })
    }
}
