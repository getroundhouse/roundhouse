//! What the other end sent, for whoever has the link to act on.

use std::sync::Arc;

use delivery::{Called, Stamp};
use tokio::sync::mpsc;

use crate::request::Unread;
use crate::shared::Shared;

/// What the other end sent, in the order it sent it, across connections. One that can't be read comes with why, so
/// what asked can be refused, as `docs/principles/protocol.md` says of a request a build doesn't know.
#[derive(Debug)]
pub enum Arrived<Out, In> {
    /// A message that had to arrive, which this end hasn't had before.
    Delivered(Result<In, Unread>, Taken<Out, In>),
    /// A request that only reads, to reply to on the connection it came on.
    Read(Result<In, Unread>, Replying<Out, In>),
    /// Something only said: not kept, and not answered.
    Said(Result<In, Unread>),
}

/// The receiving half of a link, which one task has.
pub struct Arrivals<Out, In> {
    pub(crate) arrived: mpsc::Receiver<Arrived<Out, In>>,
}

impl<Out, In> Arrivals<Out, In> {
    /// The next thing the other end sent, or `None` once every handle to the link has gone.
    pub async fn next(&mut self) -> Option<Arrived<Out, In>> {
        self.arrived.recv().await
    }
}

/// A message that had to arrive, to be done with or answered. Until it is, the other end keeps it, unless it asks, in
/// which case the other end keeps it until it's answered. Dropped, it's done with, as [`Taken::done`] says.
#[must_use = "what was taken is done with or answered, and dropping it says it's done with"]
pub struct Taken<Out, In> {
    pub(crate) shared: Arc<Shared<Out, In>>,
    pub(crate) stamp: Stamp,
    pub(crate) asks: bool,
}

impl<Out, In> Taken<Out, In> {
    /// Whether the other end waits for an answer to it.
    pub fn asks(&self) -> bool {
        self.asks
    }

    /// It's done with: whatever it asked is recorded, or can't be lost any other way, so the other end can let go of
    /// it. One that asked goes unanswered, and whoever asked waits for as long as it's willing to.
    pub fn done(self) {}

    /// Answers it. The answer has to arrive too, so it's kept until the other end has it.
    pub fn answer(self, message: Out) {
        self.shared.end.lock().answer(self.stamp, message);
    }
}

impl<Out, In> Drop for Taken<Out, In> {
    fn drop(&mut self) {
        self.shared.end.lock().done(self.stamp);
        self.shared.to_write.notify_one();
    }
}

impl<Out, In> std::fmt::Debug for Taken<Out, In> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Taken").field("stamp", &self.stamp).field("asks", &self.asks).finish_non_exhaustive()
    }
}

/// A request that only reads, to reply to. Dropped, it's never replied to, and whoever asked waits until its
/// connection ends.
#[must_use = "a read is replied to"]
pub struct Replying<Out, In> {
    pub(crate) shared: Arc<Shared<Out, In>>,
    pub(crate) call: Called,
}

impl<Out, In> Replying<Out, In> {
    /// Replies. False if the connection it came on has gone, and whoever asked with it.
    pub fn answer(self, message: Out) -> bool {
        let replied = self.shared.end.lock().reply(self.call, message);
        self.shared.to_write.notify_one();
        replied
    }
}

impl<Out, In> std::fmt::Debug for Replying<Out, In> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Replying").field("call", &self.call).finish_non_exhaustive()
    }
}
