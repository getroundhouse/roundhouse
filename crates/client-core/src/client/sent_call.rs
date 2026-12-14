use std::marker::PhantomData;

use protocol::client::{ClientResponse, Reply as _, Request};

use super::{ClientError, Connection, Result};

pub(in crate::client) struct SentCall<R> {
    reply: flume::Receiver<Result<ClientResponse>>,
    connection: Connection,
    _attempt: Option<crate::diagnostics::Attempt>,
    request: PhantomData<fn() -> R>,
}

impl<R: Request> SentCall<R> {
    pub(super) fn new(
        reply: flume::Receiver<Result<ClientResponse>>,
        connection: Connection,
        attempt: Option<crate::diagnostics::Attempt>,
    ) -> Self {
        Self { reply, connection, _attempt: attempt, request: PhantomData }
    }

    pub(in crate::client) fn reply(self) -> Result<R::Reply> {
        let response = self.reply.recv().map_err(|_| ClientError::Disconnected)??;
        let reply = R::Reply::read(response).map_err(|response| ClientError::Unexpected(format!("{response:?}")))?;
        self.connection.inner.folding.fold(&reply);
        Ok(reply)
    }
}
