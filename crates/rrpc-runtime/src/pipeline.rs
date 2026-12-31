use std::collections::HashMap;
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use rrpc_core::{Context, Error, Response, Result};
use tokio::sync::{OwnedMutexGuard, OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::drain::CommandTicket;
use crate::frame::{Frame, Start};
use crate::limits::within;
use crate::{Limits, Pipe, Server};

#[derive(Default)]
pub(crate) struct Gates(Mutex<HashMap<Vec<u8>, Weak<Gate>>>);

pub(crate) struct Gate {
    pub(crate) lock: Arc<tokio::sync::Mutex<()>>,
    slots: Arc<Semaphore>,
}

/// Keeps its gate alive so later calls on the key wait for the same lock.
pub(crate) struct Turn {
    _lock: OwnedMutexGuard<()>,
    _gate: Arc<Gate>,
}

impl Gate {
    pub(crate) async fn turn(self: Arc<Self>) -> Turn {
        Turn { _lock: self.lock.clone().lock_owned().await, _gate: self }
    }
}

impl Gates {
    // The last reply can reach the caller before EOF reaches the server.
    // Overlapping streams share capacity and serialize handlers, never idle reads.
    pub(crate) fn get(&self, key: Vec<u8>, limits: Limits) -> Arc<Gate> {
        let mut gates = self.0.lock();
        if let Some(gate) = gates.get(&key).and_then(Weak::upgrade) {
            return gate;
        }
        gates.retain(|_, gate| gate.strong_count() > 0);
        let gate = Arc::new(Gate { lock: Arc::default(), slots: Arc::new(Semaphore::new(limits.per_key())) });
        gates.insert(key, Arc::downgrade(&gate));
        gate
    }
}

struct Order {
    command: Option<CommandTicket>,
    key: Vec<u8>,
    gate: Arc<Gate>,
}

struct Reservation {
    gate: Arc<Gate>,
    ticket: u64,
    deadline: Instant,
    _global: OwnedSemaphorePermit,
    _key: OwnedSemaphorePermit,
    command: Option<CommandTicket>,
}

struct Received {
    reservation: Reservation,
    cx: Context,
    input: Vec<u8>,
}

enum Returning {
    Handled(Reservation, Result<Response>),
    Refused { ticket: u64, deadline: Instant, error: Error },
}

impl Server {
    pub(crate) async fn pipeline(
        &self,
        pipe: &mut Pipe,
        start: Instant,
        request: Start,
        permit: OwnedSemaphorePermit,
    ) -> Result<()> {
        // Allow the previous burst to be waiting for EOF without reserving call slots.
        let _stream = self.streams.try_acquire().map_err(|_| Error::Overloaded)?;
        let mut writer = pipe.writer()?;
        let (requests, incoming) = mpsc::channel(self.limits.per_key());
        let (answers, outgoing) = mpsc::channel(self.limits.per_key());
        let first = (start, request, permit);
        // Keep the ticket through queued replies even if the reader sees EOF first.
        let mut order = None;
        let read = self.read_burst(pipe, first, requests, answers.clone(), &mut order);
        let handle = self.dispatch_burst(incoming, answers);
        tokio::try_join!(read, handle, write_replies(&mut writer, outgoing, self.limits))?;
        Ok(())
    }

    // An older server cannot derive a key from an unknown method or unreadable arguments.
    // Only a call it can dispatch establishes the key for the rest of this stream.
    fn receive(
        &self,
        request: Start,
        start: Instant,
        ticket: u64,
        initial: Option<OwnedSemaphorePermit>,
        order: &mut Option<Order>,
    ) -> Result<Received> {
        if request.watching || request.minimum.is_some() || request.incremental {
            return Err(Error::Malformed);
        }
        let (cx, deadline) = self.context(&request, start)?;
        let key = self.router.order(&request.name, &request.input)?.ok_or(Error::Malformed)?;
        let current = match order {
            Some(current) if current.key != key => return Err(Error::Malformed),
            Some(current) => current,
            None => order.insert(Order { gate: self.gates.get(key.clone(), self.limits), key, command: None }),
        };
        let gate = current.gate.clone();
        let mut reservation = Reservation {
            ticket,
            deadline,
            _global: initial.or_else(|| self.calls.clone().try_acquire_owned().ok()).ok_or(Error::Overloaded)?,
            _key: gate.slots.clone().try_acquire_owned().map_err(|_| Error::Overloaded)?,
            gate,
            command: None,
        };
        if let Some(drain) = &self.drain {
            drain.admit(cx.method().kind, &mut current.command)?;
            reservation.command.clone_from(&current.command);
        }
        Ok(Received { reservation, cx, input: request.input })
    }

    // Capture each deadline on arrival even while the preceding handler is blocked.
    async fn read_burst(
        &self,
        pipe: &mut Pipe,
        first: (Instant, Start, OwnedSemaphorePermit),
        requests: mpsc::Sender<Received>,
        answers: mpsc::Sender<Returning>,
        order: &mut Option<Order>,
    ) -> Result<()> {
        let (mut start, mut request, permit) = first;
        let mut initial = Some(permit);
        let mut ticket = 0_u64;
        let mut through = start;
        loop {
            let remaining = request.remaining;
            match self.receive(request, start, ticket, initial.take(), order) {
                Ok(work) => {
                    through = through.max(work.reservation.deadline);
                    // Every queued request owns one of the permits that bound this channel.
                    requests.try_send(work).map_err(|_| Error::Internal)?;
                }
                Err(error @ (Error::Unsupported | Error::Unavailable | Error::Overloaded | Error::Expired)) => {
                    let deadline = start + self.limits.io_timeout.min(remaining);
                    let refusal = Returning::Refused { ticket, deadline, error };
                    answers.send(refusal).await.map_err(|_| Error::Disconnected)?;
                }
                Err(error) => return Err(error),
            }

            let expected = ticket.checked_add(1).ok_or(Error::Malformed)?;
            let idle = through.max(Instant::now() + self.limits.io_timeout);
            (start, (ticket, request)) = match within(idle, pipe.next::<(u64, Start)>(self.limits)).await {
                Err(Error::Disconnected) => return Ok(()),
                other => other?,
            };
            if ticket != expected {
                return Err(Error::Malformed);
            }
        }
    }

    async fn dispatch_burst(
        &self,
        mut incoming: mpsc::Receiver<Received>,
        answers: mpsc::Sender<Returning>,
    ) -> Result<()> {
        while let Some(Received { reservation, cx, input }) = incoming.recv().await {
            let deadline = reservation.deadline;
            let turn = within(deadline, async { Ok(reservation.gate.clone().turn().await) }).await?;
            let (result, (turn, reservation)) = within(deadline, self.run(cx, input, (turn, reservation))).await?;
            // The effects are uncertain, so nothing later in the burst can build on them.
            if let Err(error @ (Error::Timeout | Error::Disconnected | Error::Malformed)) = result {
                return Err(error);
            }
            drop(turn);
            answers.send(Returning::Handled(reservation, result)).await.map_err(|_| Error::Disconnected)?;
        }
        Ok(())
    }
}

async fn write_replies(pipe: &mut Pipe, mut replies: mpsc::Receiver<Returning>, limits: Limits) -> Result<()> {
    let mut resolving = JoinSet::<(Reservation, Frame)>::new();
    let mut open = true;
    while open || !resolving.is_empty() {
        tokio::select! {
            biased;
            Some(answer) = resolving.join_next(), if !resolving.is_empty() => {
                let (slot, frame) = answer.map_err(|_| Error::Internal)?;
                write_reply(pipe, limits, slot.ticket, slot.deadline, frame).await?;
            }
            response = replies.recv(), if open => match response {
                Some(Returning::Handled(slot, result)) => {
                    resolving.spawn(resolve(slot, result));
                }
                Some(Returning::Refused { ticket, deadline, error }) => {
                    // Refusals have no permit. Write them here so a slow reader bounds intake.
                    write_reply(pipe, limits, ticket, deadline, Frame::Failed(error)).await?;
                }
                None => open = false,
            },
        }
    }
    Ok(())
}

async fn resolve(slot: Reservation, result: Result<Response>) -> (Reservation, Frame) {
    let result = match result {
        Ok(Response::Reply(data)) => Ok(data),
        Ok(Response::Pending(pending)) => within(slot.deadline, pending).await,
        Ok(Response::Refused(_) | Response::Feed { .. } | Response::Deferred { .. }) => Err(Error::Malformed),
        Err(e) => Err(e),
    };
    (slot, result.map_or_else(Frame::Failed, Frame::Reply))
}

async fn write_reply(pipe: &mut Pipe, limits: Limits, ticket: u64, deadline: Instant, frame: Frame) -> Result<()> {
    let end = deadline.min(Instant::now() + limits.io_timeout);
    match within(end, pipe.write((ticket, frame), limits.frame_bytes)).await {
        Err(Error::TooLarge) if pipe.send.is_some() => {
            within(end, pipe.write((ticket, Frame::Failed(Error::TooLarge)), limits.frame_bytes)).await
        }
        result => result,
    }
}
