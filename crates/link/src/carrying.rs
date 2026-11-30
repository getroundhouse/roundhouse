//! Running one connection: reading what the other end writes, and writing what this end has for it.

use std::io;
use std::sync::Arc;

use delivery::{Arrived as Brought, Connection, Frame};

use crate::arrivals::{Arrived, Replying, Taken};
use crate::link::Link;
use crate::request::{Failed, Unread};
use crate::shared::Shared;
use crate::wire::{Reads, Writes};

/// Why a connection stopped being carried.
#[derive(Debug)]
pub enum Ended {
    /// The other end closed it.
    Closed,
    /// Reading or writing it failed.
    Failed(io::Error),
    /// Another connection took its place, or the other end is gone for good.
    LetGo,
}

impl<Out: Clone + Send + 'static, In: Send + 'static> Link<Out, In> {
    /// Carries the link on a connection until it ends, in place of any it was on. It starts after the protocol's own
    /// hello, which picks the version `reader` and `writer` speak. What had to arrive and hadn't is written again,
    /// and what the other end writes again is taken once. Dropped, it lets go of the connection. One that another
    /// connection took the place of ends once its read or write does, which closing the old connection sees to.
    pub async fn carry(&self, mut reader: impl Reads<In>, mut writer: impl Writes<Out>) -> Ended {
        let carried = Carried { shared: self.shared.clone(), connection: self.shared.connect() };
        tokio::select! {
            ended = carried.read(&mut reader) => ended,
            ended = carried.write(&mut writer) => ended,
        }
    }
}

/// A connection being carried, which is let go of when this is dropped, however that comes about.
struct Carried<Out, In> {
    shared: Arc<Shared<Out, In>>,
    connection: Connection,
}

impl<Out, In> Drop for Carried<Out, In> {
    fn drop(&mut self) {
        self.shared.disconnect(self.connection);
    }
}

impl<Out: Clone + Send + 'static, In: Send + 'static> Carried<Out, In> {
    async fn read(&self, reader: &mut impl Reads<In>) -> Ended {
        loop {
            let frame = match reader.read().await {
                Ok(Some(frame)) => frame,
                Ok(None) => return Ended::Closed,
                Err(e) => return Ended::Failed(e),
            };
            if !self.shared.is_on(self.connection) {
                return Ended::LetGo;
            }
            let brought = self.shared.end.lock().read(self.connection, frame);
            // A hello lets this end write, and what was taken moves how far it says it got.
            self.shared.to_write.notify_one();
            if let Some(brought) = brought {
                self.pass_on(brought).await;
            }
        }
    }

    async fn pass_on(&self, brought: Brought<Out, Result<In, Unread>, crate::shared::Waiter<In>>) {
        let arrived = match brought {
            Brought::Answer { waiter, answer: came, .. } | Brought::Reply { waiter, reply: came } => {
                // Whoever asked may have stopped waiting.
                let _ = waiter.send(came.map_err(Failed::Unread));
                return;
            }
            Brought::Delivered { stamp, asks, message } => {
                Arrived::Delivered(message, Taken { shared: self.shared.clone(), stamp, asks })
            }
            Brought::Call { call, message } => Arrived::Read(message, Replying { shared: self.shared.clone(), call }),
            Brought::Said { message } => Arrived::Said(message),
        };
        // With nobody left to take it, what had to arrive is done with as it's dropped.
        let _ = self.shared.arrivals.send(arrived).await;
    }

    async fn write(&self, writer: &mut impl Writes<Out>) -> Ended {
        loop {
            let more = self.shared.to_write.notified();
            tokio::pin!(more);
            more.as_mut().enable();
            let frame: Option<Frame<Out>> = {
                let mut end = self.shared.end.lock();
                if end.connection() != Some(self.connection) {
                    return Ended::LetGo;
                }
                end.write(self.connection)
            };
            // Asking for the next frame can empty the queue with nothing to write, as when everything kept from
            // before turns out to have arrived, so whoever waits for room looks again either way.
            self.shared.room.notify_waiters();
            let Some(frame) = frame else {
                more.await;
                continue;
            };
            if let Err(e) = writer.write(&frame).await {
                return Ended::Failed(e);
            }
        }
    }
}
