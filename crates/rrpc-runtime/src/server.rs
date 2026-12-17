use std::sync::Arc;

use rrpc_core::{Context, Delivery, Error, Kind, Response, Result, Router, Source};
use tokio::io::AsyncReadExt;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use crate::frame::{First, Frame, Start};
use crate::limits::within;
use crate::pipeline::Gates;
use crate::{Limits, Pipe};

#[derive(Clone)]
pub struct Server {
    pub(crate) router: Arc<Router>,
    pub(crate) limits: Limits,
    pub(crate) calls: Arc<Semaphore>,
    watches: Arc<Semaphore>,
    pub(crate) gates: Arc<Gates>,
    pub(crate) streams: Arc<Semaphore>,
}

impl Server {
    pub fn new(router: Router, limits: Limits) -> Self {
        Self {
            router: Arc::new(router),
            gates: Arc::default(),
            streams: Arc::new(Semaphore::new(limits.calls.saturating_mul(2))),
            limits,
            calls: Arc::new(Semaphore::new(limits.calls)),
            watches: Arc::new(Semaphore::new(limits.watches)),
        }
    }

    /// Serve one already negotiated stream. Clone the same server for every stream on a connection.
    pub async fn serve(&self, mut pipe: Pipe) -> Result<()> {
        let start = Instant::now();
        let result = self.exchange(&mut pipe, start).await;
        if let Err(error) = result {
            if pipe.send.is_none() {
                return Err(error);
            }
            within(Instant::now() + self.limits.io_timeout, pipe.write(Frame::Failed(error), self.limits.frame_bytes))
                .await?;
        }
        Ok(())
    }

    async fn exchange(&self, pipe: &mut Pipe, start: Instant) -> Result<()> {
        let permit = self.calls.clone().try_acquire_owned().map_err(|_| Error::Overloaded)?;
        let limit = self.limits.frame_bytes;
        let request = match within(start + self.limits.io_timeout, pipe.read(limit)).await? {
            First::Ordered(request) => return self.pipeline(pipe, start, request, permit).await,
            First::Single(request) => request,
        };
        let (cx, deadline) = self.context(&request, start)?;
        let is_call = matches!(cx.method().kind, Kind::Command(_) | Kind::Query(_));
        let open = if is_call { deadline } else { deadline.min(start + self.router.spec.open_timeout) };
        let cx = cx.with_open_deadline(open.into_std());
        let incremental = cx.incremental();
        let watch = if request.watching {
            Some(self.watches.clone().try_acquire_owned().map_err(|_| Error::Overloaded)?)
        } else {
            None
        };
        let response = within(open, self.handle(&request.name, cx, request.input)).await?;
        let (initial, through, next, accept_by) = match response {
            Response::Pending(result) => {
                let data = within(deadline, result).await?;
                return within(deadline, pipe.write(Frame::Reply(data), limit)).await;
            }
            Response::Reply(data) => return within(deadline, pipe.write(Frame::Reply(data), limit)).await,
            Response::Refused(data) => return within(open, pipe.write(Frame::Refused(data), limit)).await,
            Response::Feed { initial, through, next } => (initial, through, next, open),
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
                (initial, through, next, deadline)
            }
        };
        if request.minimum.is_some_and(|n| through < n) {
            return Err(Error::Lagged);
        }
        if initial.len() > self.limits.snapshot_bytes || self.limits.page_bytes == 0 {
            return Err(Error::TooLarge);
        }
        let accepted = Frame::Accepted { through, size: initial.len() as u64 };
        within(accept_by, pipe.write(accepted, limit)).await?;
        for chunk in initial.chunks(self.limits.page_bytes) {
            within(deadline, pipe.write(Frame::Page(chunk.to_vec()), limit)).await?;
        }
        drop(initial);
        drop(permit);
        if let Some(slot) = watch {
            self.follow(pipe, next, slot, incremental).await?;
        }
        Ok(())
    }

    pub(crate) fn context(&self, request: &Start, start: Instant) -> Result<(Context, Instant)> {
        let spec = &self.router.spec;
        if request.direction != spec.direction {
            return Err(Error::Incompatible);
        }
        let method = spec.method(&request.name)?;
        let is_call = matches!(method.kind, Kind::Command(_) | Kind::Query(_));
        if is_call && (request.watching || request.minimum.is_some()) {
            return Err(Error::Malformed);
        }
        let budget = method.timeout.unwrap_or(spec.read_timeout).min(request.remaining);
        let deadline = start.checked_add(budget).ok_or(Error::Malformed)?;
        let incremental = request.incremental.unwrap_or(false);
        if incremental && (!request.watching || !matches!(method.kind,Kind::Events(p) if p.retained())) {
            return Err(Error::Unsupported);
        }
        let cx = Context::incoming(
            method,
            deadline.into_std(),
            request.id.clone(),
            &request.input,
            request.minimum,
            request.watching,
        )?
        .with_incremental(incremental);
        Ok((cx, deadline))
    }

    async fn handle(&self, name: &str, cx: Context, input: Vec<u8>) -> Result<Response> {
        let Some(key) = self.router.order(name, &input)? else {
            return self.router.dispatch(name, cx, input).await;
        };
        let gate = self.gates.get(key, self.limits);
        let _guard = gate.lock.lock().await;
        self.router.dispatch(name, cx, input).await
    }

    async fn follow(
        &self,
        pipe: &mut Pipe,
        next: Option<Source>,
        _slot: OwnedSemaphorePermit,
        incremental: bool,
    ) -> Result<()> {
        let mut next = next.unwrap_or_else(|| Box::new(|| Box::pin(std::future::pending())));
        loop {
            let item = tokio::select! {
                biased;
                _ = pipe.recv.read_u8() => return Ok(()),
                item = next() => item?,
            };
            let frame = match item {
                Delivery::Value(value, through) => Frame::Value(value, through),
                Delivery::Progress(through) => Frame::Progress(through),
                Delivery::Replace(_, _) => return Err(Error::Lagged),
            };
            let write =
                within(Instant::now() + self.limits.io_timeout, pipe.write(frame, self.limits.frame_bytes)).await;
            if write == Err(Error::TooLarge) && !incremental {
                return Err(Error::Lagged);
            }
            write?;
        }
    }
}
