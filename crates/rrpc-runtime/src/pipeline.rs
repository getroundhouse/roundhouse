use std::collections::HashMap;
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use rrpc_core::{Context, Error, Response, Result};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::frame::{Frame, Start};
use crate::limits::within;
use crate::{Limits, Pipe, Server};

#[derive(Default)]
pub(crate) struct Gates(Mutex<HashMap<Vec<u8>, Weak<Gate>>>);

pub(crate) struct Gate {
    pub(crate) lock: tokio::sync::Mutex<()>,
    slots: Arc<Semaphore>,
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
        let gate =
            Arc::new(Gate { lock: tokio::sync::Mutex::new(()), slots: Arc::new(Semaphore::new(limits.per_key())) });
        gates.insert(key, Arc::downgrade(&gate));
        gate
    }
}

struct Reservation {
    ticket: u64,
    deadline: Instant,
    _global: OwnedSemaphorePermit,
    _key: OwnedSemaphorePermit,
}

struct Received {
    reservation: Reservation,
    cx: Context,
    input: Vec<u8>,
}

enum Returning {
    Handled(Reservation, Result<Response>),
    Overloaded { ticket: u64, deadline: Instant },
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
        let key = self.router.order(&request.name, &request.input)?.ok_or(Error::Malformed)?;
        let gate = self.gates.get(key.clone(), self.limits);
        let mut writer = pipe.writer()?;
        let (requests, incoming) = mpsc::channel(self.limits.per_key());
        let (answers, outgoing) = mpsc::channel(self.limits.per_key());
        let first = (start, request, permit);
        let read = self.read_burst(pipe, first, &key, &gate, requests, answers.clone());
        let handle = self.dispatch_burst(incoming, &gate, answers);
        tokio::try_join!(read, handle, write_replies(&mut writer, outgoing, self.limits))?;
        Ok(())
    }

    // Capture each deadline on arrival even while the preceding handler is blocked.
    async fn read_burst(
        &self,
        pipe: &mut Pipe,
        first: (Instant, Start, OwnedSemaphorePermit),
        key: &[u8],
        gate: &Gate,
        requests: mpsc::Sender<Received>,
        answers: mpsc::Sender<Returning>,
    ) -> Result<()> {
        let (mut start, mut request, permit) = first;
        let mut initial = Some(permit);
        let mut ticket = 0_u64;
        let mut through = start;
        loop {
            let (cx, deadline) = self.context(&request, start)?;
            through = through.max(deadline);
            let global = initial.take().or_else(|| self.calls.clone().try_acquire_owned().ok());
            let reservation = global.and_then(|permit| {
                Some(Reservation {
                    ticket,
                    deadline,
                    _global: permit,
                    _key: gate.slots.clone().try_acquire_owned().ok()?,
                })
            });
            if let Some(reservation) = reservation {
                // Every queued request owns one of the permits that bound this channel.
                let work = Received { reservation, cx, input: request.input };
                requests.try_send(work).map_err(|_| Error::Internal)?;
            } else {
                drop((cx, request));
                answers.send(Returning::Overloaded { ticket, deadline }).await.map_err(|_| Error::Disconnected)?;
            }

            let expected = ticket.checked_add(1).ok_or(Error::Malformed)?;
            let idle = through.max(Instant::now() + self.limits.io_timeout);
            (start, (ticket, request)) = match within(idle, pipe.next::<(u64, Start)>(self.limits)).await {
                Err(Error::Disconnected) => return Ok(()),
                other => other?,
            };
            if ticket != expected || self.router.order(&request.name, &request.input)?.as_deref() != Some(key) {
                return Err(Error::Malformed);
            }
        }
    }

    async fn dispatch_burst(
        &self,
        mut incoming: mpsc::Receiver<Received>,
        gate: &Gate,
        answers: mpsc::Sender<Returning>,
    ) -> Result<()> {
        while let Some(Received { reservation, cx, input }) = incoming.recv().await {
            let deadline = reservation.deadline;
            let turn = within(deadline, async { Ok(gate.lock.lock().await) }).await?;
            let result = within(deadline, self.router.dispatch(cx.method().name, cx, input)).await;
            // Dropping a timed-out future cannot establish completion of its effects.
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
                Some(Returning::Overloaded { ticket, deadline }) => {
                    // Refusals have no permit. Write them here so a slow reader bounds intake.
                    write_reply(pipe, limits, ticket, deadline, Frame::Failed(Error::Overloaded)).await?;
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
        Ok(Response::Refused(_) | Response::Feed { .. }) => Err(Error::Malformed),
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
