use std::collections::VecDeque;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ClientMessageId, Seq};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

use super::super::LiveSession;
use super::{Outgoing, Wake};
use crate::error::internal;

// Enough for a burst of steers. Bound both requests with bodies and the IDs left after handing them over.
pub(in super::super) const CAPACITY: usize = 64;

pub(in super::super) struct Outbox {
    slots: Arc<Semaphore>,
    recovering: tokio::sync::Mutex<()>,
    waiting: Mutex<VecDeque<Outgoing>>,
    ready: Notify,
}

impl Outbox {
    pub(in super::super) fn new() -> Self {
        Self {
            slots: Arc::new(Semaphore::new(CAPACITY)),
            recovering: tokio::sync::Mutex::new(()),
            waiting: Mutex::default(),
            ready: Notify::new(),
        }
    }

    pub(in super::super) fn close(&self) {
        let mut waiting = self.waiting.lock();
        self.slots.close();
        waiting.clear();
    }

    pub(super) async fn next(&self) -> Outgoing {
        loop {
            if let Some(next) = self.waiting.lock().pop_front() {
                return next;
            }
            self.ready.notified().await;
        }
    }

    pub(in super::super) fn wake(&self, wake: Wake) {
        self.push(Outgoing::Wake(wake));
    }

    pub(in super::super) fn push(&self, mut next: Outgoing) {
        let mut waiting = self.waiting.lock();
        if self.slots.is_closed() {
            return;
        }
        if let Outgoing::Deliver { seq, slots } = &mut next
            && let Some(Outgoing::Deliver { seq: through, slots: held }) = waiting.back_mut()
        {
            *through = (*through).max(*seq);
            if let Some(slot) = slots.take() {
                match held {
                    Some(held) => held.merge(slot),
                    None => *held = Some(slot),
                }
            }
            return;
        }
        if let Outgoing::Wake(wake) = &next {
            // One of each wake between admitted requests, with at most one log range between wakes.
            for queued in waiting.iter_mut().rev() {
                if matches!(queued, Outgoing::Deliver { slots: None, .. }) {
                    continue;
                }
                let Outgoing::Wake(earlier) = queued else { break };
                if earlier == wake {
                    return;
                }
                if let (Wake::Allowed { agent, first, through }, Wake::Allowed { agent: current, through: last, .. }) =
                    (earlier, wake)
                {
                    if agent != current {
                        *first = *last;
                        *agent = *current;
                    }
                    *through = *last;
                    return;
                }
            }
        }
        waiting.push_back(next);
        self.ready.notify_one();
    }
}

impl LiveSession {
    /// Reserve before joining the FIFO submission lock. The request handler owns preparation even
    /// after a disconnect. The delivery task keeps the slot until it finishes the handoff.
    pub(in super::super) fn reserve(&self) -> Result<OwnedSemaphorePermit, ApiError> {
        self.outgoing.slots.clone().try_acquire_owned().map_err(|e| match e {
            tokio::sync::TryAcquireError::Closed => internal("the session has stopped"),
            tokio::sync::TryAcquireError::NoPermits => busy(),
        })
    }

    /// Older clients have only the message ID. Even when preparation and delivery are full,
    /// one lookup can recover a committed send without queuing more work or delaying Stop.
    pub(super) async fn recover_recorded(
        &self,
        id: Option<ClientMessageId>,
        refused: ApiError,
    ) -> Result<Seq, ApiError> {
        let Ok(_read) = self.outgoing.recovering.try_lock() else { return Err(refused) };
        let hub = self.hub()?;
        self.sent_before(&hub, id).await?.ok_or(refused)
    }
}

pub(in super::super) fn busy() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "This chat has too many pending requests. Try again when it catches up.")
}

#[tokio::test]
async fn adjacent_prompts_share_a_notification_and_keep_their_slots_through_delivery() {
    let outbox = Outbox::new();
    for n in 0..CAPACITY {
        let slot = outbox.slots.clone().try_acquire_owned().unwrap();
        outbox.push(Outgoing::Deliver { seq: Seq::new(n as u64 + 1), slots: Some(slot) });
    }
    for _ in 0..1_000 {
        outbox.wake(Wake::TellTheMode);
        outbox.wake(Wake::ReconnectToolServers);
        outbox.wake(Wake::PendingStop);
    }
    assert_eq!(outbox.waiting.lock().len(), 4);
    let Outgoing::Deliver { seq, slots } = outbox.next().await else { panic!("expected a prompt") };
    assert_eq!(seq.get(), CAPACITY as u64);
    assert_eq!(outbox.slots.available_permits(), 0);
    drop(slots);
    assert_eq!(outbox.slots.available_permits(), CAPACITY);
}
