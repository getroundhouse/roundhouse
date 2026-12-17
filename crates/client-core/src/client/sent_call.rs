use std::marker::PhantomData;
use std::time::Instant;

use protocol::client::{ClientResponse, Reply as _, Request};

use super::{ClientError, Connection, Result};

pub(in crate::client) struct SentCall<R> {
    id: u64,
    reply: flume::Receiver<Result<ClientResponse>>,
    connection: Connection,
    _attempt: Option<crate::diagnostics::Attempt>,
    request: PhantomData<fn() -> R>,
}

impl<R: Request> SentCall<R> {
    pub(super) fn new(
        id: u64,
        reply: flume::Receiver<Result<ClientResponse>>,
        connection: Connection,
        attempt: Option<crate::diagnostics::Attempt>,
    ) -> Self {
        Self { id, reply, connection, _attempt: attempt, request: PhantomData }
    }

    pub(in crate::client) fn reply(self) -> Result<R::Reply> {
        self.finish(self.reply.recv().map_err(|_| ClientError::Disconnected)??)
    }

    /// A late reply to an optional read can be ignored without closing the whole connection.
    pub(super) fn reply_until(self, deadline: Instant) -> Result<R::Reply> {
        match self.reply.recv_deadline(deadline) {
            Ok(response) => self.finish(response?),
            Err(flume::RecvTimeoutError::Disconnected) => Err(ClientError::Disconnected),
            Err(flume::RecvTimeoutError::Timeout) => {
                self.connection.inner.pending.lock().remove(&self.id);
                Err(rrpc::Error::Timeout.into())
            }
        }
    }

    fn finish(&self, response: ClientResponse) -> Result<R::Reply> {
        let reply = R::Reply::read(response).map_err(|response| ClientError::Unexpected(format!("{response:?}")))?;
        self.connection.fold(&reply);
        Ok(reply)
    }
}
