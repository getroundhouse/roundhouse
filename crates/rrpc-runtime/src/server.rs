use std::sync::Arc;

use rrpc_core::{Context, Delivery, Error, Kind, Response, Result, Router, Source};
use tokio::io::AsyncReadExt;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use crate::frame::{Frame, Start};
use crate::limits::within;
use crate::{Limits, Pipe};

#[derive(Clone)]
pub struct Server {
    router: Arc<Router>,
    limits: Limits,
    calls: Arc<Semaphore>,
    watches: Arc<Semaphore>,
    lanes: Arc<parking_lot::Mutex<crate::order::Lanes>>,
}

impl Server {
    pub fn new(router: Router, limits: Limits) -> Self {
        Self {
            router: Arc::new(router),
            lanes: Arc::default(),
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
        let permit = self.calls.try_acquire().map_err(|_| Error::Overloaded)?;
        let limit = self.limits.frame_bytes;
        let request: Start = within(start + self.limits.io_timeout, pipe.read(limit)).await?;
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
        let open = if is_call { deadline } else { deadline.min(start + spec.open_timeout) };
        let incremental = request.incremental.unwrap_or(false);
        if incremental && (!request.watching || !matches!(method.kind,Kind::Events(p) if p.retained())) {
            return Err(Error::Unsupported);
        }
        let cx = Context::incoming(
            method,
            deadline.into_std(),
            request.id,
            &request.input,
            request.minimum,
            request.watching,
        )?
        .with_incremental(incremental);
        let watch = if request.watching {
            Some(self.watches.clone().try_acquire_owned().map_err(|_| Error::Overloaded)?)
        } else {
            None
        };
        let response = within(open, self.handle(&request.name, cx, request.input)).await?;
        match response {
            Response::Reply(data) => within(deadline, pipe.write(Frame::Reply(data), limit)).await,
            Response::Refused(data) => within(open, pipe.write(Frame::Refused(data), limit)).await,
            Response::Feed { initial, through, next } => {
                if request.minimum.is_some_and(|n| through < n) {
                    return Err(Error::Lagged);
                }
                if initial.len() > self.limits.snapshot_bytes || self.limits.page_bytes == 0 {
                    return Err(Error::TooLarge);
                }
                let accepted = Frame::Accepted { through, size: initial.len() as u64 };
                within(open, pipe.write(accepted, limit)).await?;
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
        }
    }

    async fn handle(&self, name: &str, cx: Context, input: Vec<u8>) -> Result<Response> {
        let _guard = if let Some(key) = self.router.order(name, &input)? {
            let lane = self.lanes.lock().lane(key, self.limits.calls)?;
            Some(lane.lock_owned().await)
        } else {
            None
        };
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
