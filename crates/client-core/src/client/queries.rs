use std::sync::Arc;
use std::task::{Context, Wake, Waker};

use protocol::client::{ClientRequest, ErrorCode};
use rrpc::{Pending, Result};

use crate::stand_in_hub::{Does, StandIn, refusing_every_start};
use crate::{Connection, Scheduled, Work};

/// A caught-up hub starts background subscriptions. Refuse them without closing the connection under test.
pub(crate) fn control_pipe(key: &str) -> (Connection, flume::Receiver<ClientRequest>) {
    StandIn::default()
        .dialed_as(key)
        .connect_pipe("test", |r| {
            Does::Answers(Box::new(refusing_every_start(&r, ErrorCode::Unsupported, "no control reads")))
        })
        .unwrap()
}

pub(crate) struct Query {
    pub(crate) request: rrpc::Request,
    pub(crate) respond: flume::Sender<Result<Vec<u8>>>,
}

impl Query {
    pub(crate) fn answers(&self, reply: impl rrpc::Message) {
        self.respond.send(Ok(rrpc::encode(reply).unwrap())).unwrap();
    }
}

pub(crate) struct Peer(pub(crate) flume::Sender<Query>);

impl rrpc::Link for Peer {
    fn enqueue(&self, request: rrpc::Request) -> Result<Pending<Vec<u8>>> {
        let deadline = request.deadline.unwrap_or_else(|| std::time::Instant::now() + request.method.timeout.unwrap());
        let (respond, response) = flume::bounded(1);
        self.0.send(Query { request, respond }).unwrap();
        Ok(Pending::new(deadline, Box::pin(async move { response.recv_async().await.unwrap() })))
    }

    fn exchange(&self, _: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
        panic!("unexpected subscription")
    }
}

struct Running(flume::Sender<()>);
impl Wake for Running {
    fn wake(self: Arc<Self>) {
        let _ = self.0.try_send(());
    }
}

struct Cancel(flume::Sender<()>);
impl Drop for Cancel {
    fn drop(&mut self) {
        let _ = self.0.try_send(());
    }
}

pub(crate) fn schedule(mut work: Work) -> std::io::Result<Scheduled> {
    let (cancel, closed) = flume::bounded(1);
    std::thread::Builder::new().spawn(move || {
        let (wake, woken) = flume::bounded(1);
        let waker = Waker::from(Arc::new(Running(wake)));
        while work.as_mut().poll(&mut Context::from_waker(&waker)).is_pending() {
            if flume::Selector::new().recv(&closed, |_| true).recv(&woken, |_| false).wait() {
                break;
            }
        }
    })?;
    Ok(Box::new(Cancel(cancel)))
}

pub(crate) struct Answering<F>(pub(crate) F);

impl<F> rrpc::Link for Answering<F>
where
    F: Fn(rrpc::Request) -> Result<Vec<u8>> + Send + Sync + 'static,
{
    fn enqueue(&self, request: rrpc::Request) -> Result<Pending<Vec<u8>>> {
        let deadline = request.deadline.unwrap_or_else(|| std::time::Instant::now() + request.method.timeout.unwrap());
        let answer = (self.0)(request);
        Ok(Pending::new(deadline, Box::pin(async move { answer })))
    }

    fn exchange(&self, _: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
        Box::pin(async { Err(rrpc::Error::Unsupported) })
    }
}
