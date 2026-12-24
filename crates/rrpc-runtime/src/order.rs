use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use parking_lot::{Mutex, MutexGuard};
use rrpc_core::{Error, Kind, Request, Result};
use tokio::runtime::Handle;
use tokio::sync::{Notify, OwnedSemaphorePermit, oneshot};
use tokio::time::{Instant, timeout_at};

use crate::drain::CommandTicket;
use crate::frame::{Frame, OrderedReply, Start};
use crate::limits::within;
use crate::{Channel, Limits, Pipe, Transport};

type Key = Vec<u8>;

/// None fences a key whose last burst may still be executing on the peer.
#[derive(Default)]
pub(crate) struct Lanes(HashMap<Key, Option<Burst>>);

#[derive(Default)]
struct Burst {
    signals: Arc<Signals>,
    queue: VecDeque<(Start, Slot)>,
    sent: HashMap<u64, Slot>,
}

#[derive(Default)]
struct Signals {
    write: Notify,
    clock: Notify,
}

struct Slot {
    deadline: Instant,
    permit: OwnedSemaphorePermit,
    command: Option<CommandTicket>,
    result: oneshot::Sender<Result<Vec<u8>>>,
}

impl Slot {
    // Sending or dropping the sender may wake a consumer that immediately enqueues again.
    // Always detach the slot and release the lanes lock first.
    fn finish(self, result: Result<Vec<u8>>) {
        drop(self.permit);
        drop(self.command);
        let _ = self.result.send(result);
    }
}

impl Lanes {
    pub(crate) fn disconnect(self) {
        for burst in self.0.into_values().flatten() {
            burst.signals.clock.notify_one();
        }
    }
}

impl Channel {
    pub(crate) fn ordered(
        &self,
        executor: &Handle,
        key: Key,
        request: &Request,
        deadline: Instant,
        result: oneshot::Sender<Result<Vec<u8>>>,
    ) -> Result<()> {
        let ordered = Start::ordered(request, self.limits.frame_bytes)?;
        let mut lanes = self.lanes.lock();
        if deadline <= Instant::now() {
            return Err(Error::Timeout);
        }
        if !lanes.0.contains_key(&key) && lanes.0.len() >= self.limits.calls {
            return Err(Error::Overloaded);
        }
        if let Some(existing) = lanes.0.get(&key) {
            let burst = existing.as_ref().ok_or(Error::Disconnected)?;
            if burst.queue.len() + burst.sent.len() >= self.limits.per_key() {
                return Err(Error::Overloaded);
            }
        }
        let transport = self.connection.borrow().clone()?.ok_or(Error::Disconnected)?.transport;
        let permit = self.reserve()?;
        let burst = lanes.0.entry(key.clone()).or_insert_with(|| Some(Burst::default()));
        let burst = burst.as_mut().ok_or(Error::Disconnected)?;
        let command = (request.method.kind == Kind::Command).then(|| self.admit_command(request.method.name));
        let start = burst.queue.is_empty() && burst.sent.is_empty();
        burst.queue.push_back((ordered, Slot { deadline, permit, command, result }));
        let signals = burst.signals.clone();
        if start {
            let driver = Driver { lanes: self.lanes.clone(), key, signals };
            drop(lanes);
            executor.spawn(driver.run(transport, self.limits));
        } else {
            drop(lanes);
            signals.write.notify_one();
            signals.clock.notify_one();
        }
        Ok(())
    }
}

struct Driver {
    lanes: Arc<Mutex<Lanes>>,
    key: Key,
    signals: Arc<Signals>,
}

impl Driver {
    // Replacement and an immediate new burst can both reuse the key.
    fn active<'a>(&self, lanes: &'a mut Lanes) -> Option<&'a mut Burst> {
        lanes.0.get_mut(&self.key)?.as_mut().filter(|b| Arc::ptr_eq(&self.signals, &b.signals))
    }

    async fn run(self, transport: Arc<dyn Transport>, limits: Limits) {
        tokio::select! {
            biased;
            () = self.timers() => (),
            result = self.exchange(transport, limits) => if let Err(error) = result {
                self.fail(self.lanes.lock(), error);
            }
        }
    }

    async fn exchange(&self, transport: Arc<dyn Transport>, limits: Limits) -> Result<()> {
        let mut reader = transport.open().await?;
        let mut writer = reader.writer()?;
        let mut writing = std::pin::pin!(self.write(&mut writer, limits));
        let mut first = true;
        loop {
            let mut reading = std::pin::pin!(reader.ordered_reply(limits, first));
            let reply = tokio::select! {
                biased;
                reply = &mut reading => reply?,
                result = &mut writing => {
                    // The peer can close its request reader before the initial refusal arrives.
                    // Finish the same read under the original timers, even with a partial prefix.
                    let end = Instant::now() + limits.io_timeout;
                    if !first || result != Err(Error::Disconnected)
                        || !matches!(within(end, reading).await, Ok(OrderedReply::Refused)) {
                        return result;
                    }
                    OrderedReply::Refused
                }
            };
            let OrderedReply::Numbered(ticket, frame) = reply else {
                self.refuse();
                return Ok(());
            };
            first = false;
            if self.complete(ticket, frame)? {
                return Ok(());
            }
        }
    }

    fn take(&self, ticket: u64) -> Result<Option<(Start, Instant)>> {
        loop {
            let mut lanes = self.lanes.lock();
            let burst = self.active(&mut lanes).ok_or(Error::Disconnected)?;
            let Some((mut start, slot)) = burst.queue.pop_front() else { return Ok(None) };
            let now = Instant::now();
            let deadline = slot.deadline;
            let expired = deadline <= now;
            let abandoned = slot.command.is_none() && slot.result.is_closed();
            if expired || abandoned {
                let idle = burst.sent.is_empty() && burst.queue.is_empty();
                if idle {
                    lanes.0.remove(&self.key);
                }
                drop(lanes);
                slot.finish(Err(if expired { Error::Timeout } else { Error::Disconnected }));
                if idle {
                    self.signals.clock.notify_one();
                }
                continue;
            }
            start.remaining = deadline - now;
            burst.sent.insert(ticket, slot);
            return Ok(Some((start, deadline)));
        }
    }

    async fn write(&self, writer: &mut Pipe, limits: Limits) -> Result<()> {
        let mut ticket = 0_u64;
        loop {
            if let Some((start, deadline)) = self.take(ticket)? {
                let end = deadline.min(Instant::now() + limits.io_timeout);
                within(end, writer.write((ticket, start), limits.frame_bytes)).await?;
                ticket = ticket.checked_add(1).ok_or(Error::Overloaded)?;
            } else {
                self.signals.write.notified().await;
            }
        }
    }

    fn complete(&self, ticket: u64, frame: Frame) -> Result<bool> {
        let result = match frame {
            Frame::Reply(bytes) => Ok(bytes),
            Frame::Failed(e) => Err(e),
            Frame::Registered
            | Frame::Refused(_)
            | Frame::Accepted { .. }
            | Frame::Page(_)
            | Frame::Value(..)
            | Frame::Progress(_) => {
                return Err(Error::Malformed);
            }
        };
        let mut lanes = self.lanes.lock();
        let burst = self.active(&mut lanes).ok_or(Error::Disconnected)?;
        let slot = burst.sent.remove(&ticket).ok_or(Error::Malformed)?;
        let result = if slot.deadline <= Instant::now() { Err(Error::Timeout) } else { result };
        if let Err(error @ (Error::Timeout | Error::Disconnected | Error::Malformed)) = result {
            let abandoned = lanes.0.insert(self.key.clone(), None);
            drop(lanes);
            drop(abandoned);
            slot.finish(Err(error));
            return Ok(true);
        }
        let idle = burst.sent.is_empty() && burst.queue.is_empty();
        if idle {
            lanes.0.remove(&self.key);
        }
        drop(lanes);
        slot.finish(result);
        if !idle {
            self.signals.clock.notify_one();
        }
        Ok(idle)
    }

    fn detach(&self, lanes: &mut Lanes) -> Option<Burst> {
        self.active(lanes)?;
        lanes.0.remove(&self.key).flatten()
    }

    fn refuse(&self) {
        let detached = self.detach(&mut self.lanes.lock());
        if let Some(burst) = detached {
            for slot in burst.sent.into_values().chain(burst.queue.into_iter().map(|(_, slot)| slot)) {
                slot.finish(Err(Error::Overloaded));
            }
        }
    }

    fn expire(&self) -> Option<Instant> {
        let mut lanes = self.lanes.lock();
        let burst = self.active(&mut lanes)?;
        let now = Instant::now();
        if burst.sent.values().any(|s| s.deadline <= now) {
            self.fail(lanes, Error::Timeout);
            return None;
        }
        let mut next = burst.sent.values().map(|s| s.deadline).min();
        let mut expired = Vec::new();
        let mut index = 0;
        while index < burst.queue.len() {
            let deadline = burst.queue[index].1.deadline;
            if deadline <= now {
                let (_, slot) = burst.queue.remove(index)?;
                expired.push(slot);
            } else {
                next = Some(next.map_or(deadline, |d| d.min(deadline)));
                index += 1;
            }
        }
        if next.is_none() {
            lanes.0.remove(&self.key);
        }
        drop(lanes);
        for slot in expired {
            slot.finish(Err(Error::Timeout));
        }
        next
    }

    async fn timers(&self) {
        while let Some(deadline) = self.expire() {
            let _ = timeout_at(deadline, self.signals.clock.notified()).await;
        }
    }

    fn fail(&self, mut lanes: MutexGuard<'_, Lanes>, error: Error) {
        let Some(burst) = self.detach(&mut lanes) else { return };
        let uncertain = !burst.sent.is_empty();
        if uncertain {
            lanes.0.insert(self.key.clone(), None);
        }
        drop(lanes);
        for slot in burst.sent.into_values() {
            slot.finish(Err(error));
        }
        for (_, slot) in burst.queue {
            slot.finish(Err(if uncertain { Error::Disconnected } else { error }));
        }
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.fail(self.lanes.lock(), Error::Disconnected);
    }
}
