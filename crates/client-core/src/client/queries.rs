use protocol::client::{ClientRequest, ErrorCode};
use rrpc::{Pending, Result};

use crate::Connection;
use crate::stand_in_hub::{Does, StandIn, refusing_every_start};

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

pub(crate) struct Peer(pub(crate) flume::Sender<Query>);

impl rrpc::Link for Peer {
    fn identity(&self, _: Option<Vec<u8>>) -> Result<rrpc::OperationId> {
        panic!("a query has no retry identity")
    }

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
