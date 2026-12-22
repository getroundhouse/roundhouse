use std::sync::Arc;

use rrpc_core::{Context, Delivery, Error, Kind, Response, Result, Router, Source};
use tokio::io::AsyncReadExt;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::time::Instant;

use crate::drain::CommandTicket;
use crate::frame::{First, Frame, Start};
use crate::limits::within;
use crate::pipeline::Gates;
use crate::{Limits, Pipe, ServerDrain};

#[derive(Clone)]
pub struct Server {
    pub(crate) router: Arc<Router>,
    pub(crate) limits: Limits,
    pub(crate) calls: Arc<Semaphore>,
    watches: Arc<Semaphore>,
    pub(crate) gates: Arc<Gates>,
    pub(crate) streams: Arc<Semaphore>,
    pub(crate) drain: Option<ServerDrain>,
}

impl Server {
    pub fn new(router: Router, limits: Limits) -> Self {
        Self {
            router: Arc::new(router),
            drain: None,
            gates: Arc::default(),
            streams: Arc::new(Semaphore::new(limits.calls.saturating_mul(2))),
            limits,
            calls: Arc::new(Semaphore::new(limits.calls)),
            watches: Arc::new(Semaphore::new(limits.watches)),
        }
    }

    /// Attach the host's shutdown cutoff when serving streams directly.
    #[must_use]
    pub fn with_server_drain(mut self, drain: ServerDrain) -> Self {
        self.drain = Some(drain);
        self
    }

    /// Serve one already negotiated stream. Clone the same server for every stream on a connection.
    pub async fn serve(&self, mut pipe: Pipe) -> Result<()> {
        let mut command = None;
        let result = async {
            let start = Instant::now();
            let permit = self.calls.clone().try_acquire_owned().map_err(|_| Error::Overloaded)?;
            let first = within(start + self.limits.io_timeout, pipe.read(self.limits.frame_bytes)).await?;
            let request = match first {
                First::Ordered(request) => return self.pipeline(&mut pipe, start, request, permit).await,
                First::Single(request) => request,
            };
            let (cx, deadline) = self.context(&request, start)?;
            if let Some(drain) = &self.drain {
                let mut ticket = None;
                drain.admit(cx.method().kind, &mut ticket)?;
                if let Some(ticket) = ticket {
                    let stream = self.streams.try_acquire().map_err(|_| Error::Overloaded)?;
                    command = Some((ticket, stream));
                }
            }
            let held = (permit, command.as_ref().map(|(ticket, _)| ticket.clone()));
            self.single(&mut pipe, request, cx, deadline, held).await
        }
        .await;
        if let Err(error) = result {
            if pipe.send.is_none() {
                return Err(error);
            }
            within(Instant::now() + self.limits.io_timeout, pipe.write(Frame::Failed(error), self.limits.frame_bytes))
                .await?;
        }
        // A flush can leave the reply buffered when the host closes the connection. The
        // caller drops its writer after reading the frame or abandoning the exchange.
        if command.is_some() {
            let _ = tokio::time::timeout(self.limits.io_timeout, pipe.recv.read_u8()).await;
        }
        Ok(())
    }

    async fn single(
        &self,
        pipe: &mut Pipe,
        request: Start,
        cx: Context,
        deadline: Instant,
        held: (OwnedSemaphorePermit, Option<CommandTicket>),
    ) -> Result<()> {
        let limit = self.limits.frame_bytes;
        let is_call = matches!(cx.method().kind, Kind::Command | Kind::Query);
        let open = Instant::from_std(cx.open_deadline());
        let incremental = cx.incremental();
        let watch = if request.watching {
            Some(self.watches.clone().try_acquire_owned().map_err(|_| Error::Overloaded)?)
        } else {
            None
        };
        // A standalone query owns this stream. A command must survive loss of its caller.
        let (response, held) = tokio::select! {
            biased;
            _ = pipe.recv.read_u8(), if cx.method().kind == Kind::Query => return Ok(()),
            answer = within(open, self.handle(cx, request.input, held)) => answer?,
        };
        let (initial, through, next, accept_by, ack) = match response {
            Response::Pending(result) => {
                let data = within(deadline, result).await?;
                return within(deadline, pipe.write(Frame::Reply(data), limit)).await;
            }
            Response::Reply(data) => return within(deadline, pipe.write(Frame::Reply(data), limit)).await,
            Response::Refused(data) => return within(open, pipe.write(Frame::Refused(data), limit)).await,
            Response::Feed { initial, through, next, ack } => (initial, through, next, open, ack),
            Response::Deferred { initial, next } => {
                if is_call {
                    return Err(Error::Malformed);
                }
                within(open, pipe.write(Frame::Registered, limit)).await?;
                let (initial, through) = tokio::select! {
                    biased;
                    _ = pipe.recv.read_u8() => return Ok(()),
                    result = within(deadline, initial) => result?,
                };
                (initial, through, next, deadline, None)
            }
        };
        self.write_baseline(pipe, request.minimum, initial, through, accept_by, deadline).await?;
        drop(held);
        if let Some(_slot) = watch {
            let next = next.unwrap_or_else(|| Box::new(|| Box::pin(std::future::pending())));
            match ack {
                Some(release) => self.retained(pipe, next, request.minimum, release).await,
                None => self.follow(pipe, next, incremental, None).await,
            }?;
        }
        Ok(())
    }

    pub(crate) fn context(&self, request: &Start, start: Instant) -> Result<(Context, Instant)> {
        let spec = &self.router.spec;
        if request.direction != spec.direction {
            return Err(Error::Incompatible);
        }
        let method = spec.method(&request.name)?;
        let is_call = matches!(method.kind, Kind::Command | Kind::Query);
        if is_call && (request.watching || request.minimum.is_some()) {
            return Err(Error::Malformed);
        }
        let budget = method.timeout.unwrap_or(spec.read_timeout).min(request.remaining);
        let deadline = start.checked_add(budget).ok_or(Error::Malformed)?;
        let incremental = request.incremental;
        if incremental && (!request.watching || !matches!(method.kind, Kind::Events(_))) {
            return Err(Error::Unsupported);
        }
        let open = if is_call { deadline } else { start.checked_add(spec.open_timeout).ok_or(Error::Malformed)? };
        let cx = Context::incoming(method, deadline.into_std(), request.minimum, request.watching)?
            .with_open_deadline(open.into_std())
            .with_incremental(incremental);
        Ok((cx, deadline))
    }

    async fn write_baseline(
        &self,
        pipe: &mut Pipe,
        minimum: Option<u64>,
        initial: Vec<u8>,
        through: u64,
        accept_by: Instant,
        deadline: Instant,
    ) -> Result<()> {
        if minimum.is_some_and(|n| through < n) {
            return Err(Error::Lagged);
        }
        if initial.len() > self.limits.snapshot_bytes || self.limits.page_bytes == 0 {
            return Err(Error::TooLarge);
        }
        let accepted = Frame::Accepted { through, size: initial.len() as u64 };
        within(accept_by, pipe.write(accepted, self.limits.frame_bytes)).await?;
        for chunk in initial.chunks(self.limits.page_bytes) {
            within(deadline, pipe.write(Frame::Page(chunk.to_vec()), self.limits.frame_bytes)).await?;
        }
        Ok(())
    }

    async fn handle<H: Send + 'static>(&self, cx: Context, input: Vec<u8>, held: H) -> Result<(Response, H)> {
        let turn = match self.router.order(cx.method().name, &input)? {
            Some(key) => Some(self.gates.get(key, self.limits).turn().await),
            None => None,
        };
        let (response, (_turn, held)) = self.run(cx, input, (turn, held)).await?;
        Ok((response?, held))
    }

    /// Dropping this stops a query, but only stops waiting for a command that has started. The handler keeps `held`
    /// until it ends, so work without a caller still counts toward limits, order and shutdown.
    pub(crate) async fn run<H: Send + 'static>(
        &self,
        cx: Context,
        input: Vec<u8>,
        held: H,
    ) -> Result<(Result<Response>, H)> {
        let (router, method) = (self.router.clone(), cx.method());
        if method.kind != Kind::Command {
            return Ok((router.dispatch(method.name, cx, input).await, held));
        }
        let running = tokio::spawn(async move {
            // The caller can give up before this task first runs.
            if Instant::from_std(cx.deadline()) <= Instant::now() {
                return (Err(Error::Timeout), held);
            }
            (router.dispatch(method.name, cx, input).await, held)
        });
        running.await.map_err(|_| Error::Internal)
    }

    async fn retained(
        &self,
        pipe: &mut Pipe,
        next: Source,
        saved: Option<u64>,
        release: rrpc_core::Acknowledge,
    ) -> Result<()> {
        // Keep only positions in flight. Neither a blocked write nor a partial acknowledgement
        // can interrupt the other half of a frame.
        const WINDOW: usize = 32;
        let (sent, mut expected) = mpsc::channel(WINDOW);
        if let Some(n) = saved {
            sent.try_send(n).map_err(|_| Error::Internal)?;
        }
        let mut writer = pipe.writer()?;
        let result = tokio::select! {
            result = self.follow(&mut writer, next, true, Some(sent)) => result,
            result = async {
                loop {
                    let (_, cursor): (_, rrpc_core::Cursor) = pipe.next(self.limits).await?;
                    // A peer can receive a complete frame before our local flush finishes.
                    // Only wait for a position if the writer already reserved its slot.
                    if expected.capacity() == WINDOW || expected.recv().await != Some(cursor.through) {
                        return Err(Error::Malformed);
                    }
                    release(cursor)?;
                }
            } => result,
        };
        pipe.send = writer.send;
        result
    }

    async fn follow(
        &self,
        pipe: &mut Pipe,
        mut next: Source,
        incremental: bool,
        sent: Option<mpsc::Sender<u64>>,
    ) -> Result<()> {
        loop {
            let item = tokio::select! {
                biased;
                _ = pipe.recv.read_u8(), if sent.is_none() => return Ok(()),
                item = next() => item?,
            };
            let (frame, through) = match item {
                Delivery::Value(value, through) => (Frame::Value(value, through), through),
                Delivery::Progress(through) => (Frame::Progress(through), through),
                Delivery::Replace(_, _) => return Err(Error::Lagged),
            };
            let slot = match &sent {
                Some(sent) => Some(sent.reserve().await.map_err(|_| Error::Disconnected)?),
                None => None,
            };
            let write =
                within(Instant::now() + self.limits.io_timeout, pipe.write(frame, self.limits.frame_bytes)).await;
            if write == Err(Error::TooLarge) && !incremental {
                return Err(Error::Lagged);
            }
            write?;
            if let Some(slot) = slot {
                slot.send(through);
            }
        }
    }
}
