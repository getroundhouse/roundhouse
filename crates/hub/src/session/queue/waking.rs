use std::mem::take;
use std::sync::Arc;

use protocol::event::{EventBody, NoticeLevel};
use protocol::model::QueuedPrompt;
use tokio::sync::{Notify, watch};
use tracing::{error, warn};

use super::super::conversation::Sending;
use super::super::{LiveSession, Origin};
use crate::hub::Hub;

/// A wake can come from inside recording. Only the queue reader turns it into a submission.
#[derive(Default)]
pub(in super::super) struct Due {
    ready: Notify,
    #[cfg(test)]
    pub(in super::super) joining: Notify,
    pending: parking_lot::Mutex<Pending>,
}

#[derive(Default)]
struct Pending {
    next_turn: bool,
    steers: bool,
    read: Option<watch::Sender<()>>,
}

impl LiveSession {
    pub(in super::super) fn wake_queue(&self) {
        self.queued.pending.lock().next_turn = true;
        self.queued.ready.notify_one();
    }

    pub(crate) fn send_the_hubs_soon(&self) {
        self.queued.pending.lock().steers = true;
        self.queued.ready.notify_one();
    }

    /// The message is durable. If the chat is full the caller can report that it's queued.
    pub(crate) async fn deliver_message(&self, between_turns: bool) {
        if between_turns {
            self.wake_queue();
        } else {
            self.send_the_hubs_soon();
        }
        if let Ok(_slot) = self.reserve() {
            self.queue_read().await;
        }
    }

    /// Everyone waiting for this pass hears when the reader drops its sender, even if a later
    /// wake already needs another pass.
    pub(in super::super) async fn queue_read(&self) {
        let mut read = self.queued.pending.lock().read.get_or_insert_with(|| watch::channel(()).0).subscribe();
        self.queued.ready.notify_one();
        tokio::select! {
            _ = read.changed() => {}
            () = self.until_ended() => {}
        }
    }

    pub(in super::super) async fn run_queue(self: Arc<Self>) {
        loop {
            tokio::select! {
                biased;
                () = self.until_ended() => return,
                () = self.queued.ready.notified() => {}
            }
            let (next_turn, steers) = {
                let mut pending = self.queued.pending.lock();
                if !pending.next_turn && !pending.steers {
                    pending.read.take();
                    continue;
                }
                (take(&mut pending.next_turn), take(&mut pending.steers))
            };
            #[cfg(test)]
            self.queued.joining.notify_waiters();
            let (_order, _edits) = tokio::select! {
                biased;
                () = self.until_ended() => return,
                locks = async { (self.submitting.lock().await, self.queue_lock.lock().await) } => locks,
            };
            let Ok(hub) = self.hub() else { return };
            let id = self.id.clone();
            let queued = hub.blocking(move |store| store.queue(&id)).await;
            if *self.ended.borrow() {
                return;
            }
            // The snapshot can include later work, even with edits locked. Follow news is written
            // in the follow's own transaction. A new wake needs its place behind waiting controls.
            let batch = {
                let mut pending = self.queued.pending.lock();
                let changed = pending.next_turn || pending.steers;
                pending.next_turn |= next_turn;
                pending.steers |= steers;
                if changed {
                    continue;
                }
                take(&mut *pending)
            };
            match queued {
                Ok(queue) => self.send_queued(&hub, queue, batch).await,
                Err(e) => error!(name: "queue.unread", session_id = %self.id, error = %e, "Couldn't read the queue"),
            }
        }
    }

    /// Choose both kinds of work from the same snapshot. Reading again for steers could
    /// pick up a message queued after a control already waiting for submission.
    async fn send_queued(&self, hub: &Arc<Hub>, queued: Vec<QueuedPrompt>, batch: Pending) {
        for (index, mut prompt) in queued.into_iter().enumerate() {
            let next = index == 0 && batch.next_turn && self.ready_for_queue();
            let sending = if next {
                prompt.prompt.separate_turn = true;
                Sending::Automatic
            } else if batch.steers && prompt.steers() {
                Sending::TheHubs
            } else {
                continue;
            };
            // Stop signals before it can take submission to hold the queue.
            if self.cancelling.try_lock().is_err() || self.state.lock().progress.queue.full() {
                break;
            }
            match self.send_from_queue(hub, prompt, sending).await {
                Ok(Some(seq)) => self.hand_over_line(seq, None).await,
                Ok(None) => {}
                Err(_) if sending.refusal(&self.state.lock()).is_some() => break,
                Err(e) => {
                    if next {
                        self.hold_the_queue().await;
                        self.record_or_log(
                            Origin::Hub,
                            EventBody::Notice { level: NoticeLevel::Error, message: e.message.clone(), subagent: None },
                        )
                        .await;
                    }
                    warn!(name: "queue.prompt_unsent", session_id = %self.id, error = e.message, "Couldn't send a queued prompt");
                    break;
                }
            }
        }
    }
}
