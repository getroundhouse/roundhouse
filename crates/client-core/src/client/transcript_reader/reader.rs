use std::sync::Arc;
use std::time::Instant;

use parking_lot::Mutex;
use protocol::client::reader::Document;
use protocol::client::transcripts::TranscriptsClient;
use protocol::client::window::{Change, Delta, ReaderId, Snapshot, Window};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::Seq;
use rrpc::{Error, Update};

use super::inbox::Watch;
use crate::transcript_log::TranscriptLog;
use crate::{Connection, Result, Scheduled};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Choice {
    pub(super) window: Window,
    generation: u64,
}

impl Choice {
    pub(super) fn at(window: Window) -> Self {
        Self { window, generation: 0 }
    }

    pub(super) fn request(&mut self, window: Window) -> bool {
        if window == self.window || !window.valid() {
            return false;
        }
        self.window = window;
        self.generation += 1;
        true
    }
}

pub(super) struct Reader {
    pub(super) document: Document,
    choice: Arc<Mutex<Choice>>,
    pub(super) wake: flume::WeakSender<()>,
    active: Option<Active>,
}

struct Active {
    deliveries: Watch<Snapshot, Delta>,
    reader: Option<ReaderId>,
    initial: Window,
    sent: Choice,
    awaiting: bool,
    moving: Option<(Scheduled, flume::Receiver<Error>)>,
}

impl Reader {
    pub(super) fn new(document: Document, choice: Arc<Mutex<Choice>>, wake: flume::WeakSender<()>) -> Self {
        Self { document, choice, wake, active: None }
    }

    pub(super) fn stop(&mut self) {
        self.active = None;
    }

    pub(super) fn caught_up(&self, held: &Mutex<Arc<TranscriptLog>>) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| !active.awaiting && active.sent == *self.choice.lock() && held.lock().complete())
    }

    pub(super) fn start(&mut self, connection: &Connection) -> Result<()> {
        let client = connection.application_client::<TranscriptsClient>().ok_or(Error::Disconnected)?;
        // A new connection opens where the reader is now. Generations belong to that watch.
        let initial = {
            let mut choice = self.choice.lock();
            choice.generation = 0;
            choice.window
        };
        let read = client.follow(self.document.clone(), initial);
        self.active = Some(Active {
            deliveries: Watch::watch(connection, self.wake.clone(), read)?,
            reader: None,
            initial,
            sent: Choice::at(initial),
            awaiting: true,
            moving: None,
        });
        Ok(())
    }

    pub(super) fn receive(&mut self, connection: &Connection, held: &Mutex<Arc<TranscriptLog>>) -> Result<bool> {
        let Some(active) = self.active.as_mut() else { return Ok(false) };
        let mut changed = false;
        if let Some((update, through)) = active.deliveries.take()? {
            match update {
                Update::Replace(snapshot) => {
                    active.moving = None;
                    active.reader = Some(snapshot.reader);
                    active.awaiting = true;
                    // rRPC can reopen the original request after a move. The new
                    // reader starts at the original window, with no prior bodies.
                    active.sent = Choice::at(active.initial);
                    if *self.choice.lock() == active.sent {
                        let mut log = held.lock();
                        Arc::make_mut(&mut log).opening(snapshot.writing, snapshot.through);
                        changed = true;
                    }
                }
                Update::Value(delta) => {
                    let choice = self.choice.lock();
                    if active.accepts(*choice, &delta) {
                        let mut log = held.lock();
                        changed = Arc::make_mut(&mut log).deliver(&self.document, delta)?;
                    }
                }
                Update::Progress => {
                    // Progress has no generation. Until the requested replacement arrives
                    // it can cover a window whose updates we discarded.
                    if !active.awaiting && *self.choice.lock() == active.sent {
                        let mut log = held.lock();
                        changed = Arc::make_mut(&mut log).progress(Seq::new(through));
                    }
                }
            }
        }
        if let Some(reader) = active.reader {
            let choice = *self.choice.lock();
            if choice != active.sent {
                active.move_to(connection, reader, choice, self.wake.clone())?;
            } else if let Some((_, errors)) = &active.moving
                && let Ok(error) = errors.try_recv()
            {
                return Err(error.into());
            }
        }
        Ok(changed)
    }
}

impl Active {
    fn accepts(&mut self, choice: Choice, delta: &Delta) -> bool {
        if choice != self.sent || delta.generation != choice.generation || delta.window != choice.window {
            return false;
        }
        if matches!(delta.change, Change::Replace { .. } | Change::Missing) {
            self.awaiting = false;
            self.moving = None;
        }
        !self.awaiting || (choice.generation == 0 && matches!(delta.change, Change::Writing(_)))
    }

    /// Enqueue in order. Waiting for an acknowledgement must not stall the next move or keep the reader open.
    fn move_to(
        &mut self,
        connection: &Connection,
        reader: ReaderId,
        choice: Choice,
        wake: flume::WeakSender<()>,
    ) -> Result<()> {
        let app = connection.ready_application()?;
        let client: TranscriptsClient = app.client_until(Instant::now() + RPC_TIMEOUT);
        let sent = client.move_window(reader, choice.window, choice.generation).enqueue()?;
        let (failed, errors) = flume::bounded(1);
        let task = app.schedule(Box::pin(async move {
            if let Err(error) = sent.await
                && failed.try_send(error).is_ok()
                && let Some(signal) = wake.upgrade()
            {
                let _ = signal.try_send(());
            }
        }))?;
        self.moving = Some((task, errors));
        self.sent = choice;
        self.awaiting = true;
        Ok(())
    }
}
