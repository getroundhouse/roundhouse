use std::sync::Arc;

use client_core::{Connection, Introduction};
use protocol::client::Request;

use crate::harness::TestHub;
use crate::pipe::byte_pipe;
use crate::runtime;
use crate::wire::CLIENT_KEY;

impl TestHub {
    /// Asks the hub as a client would, over a connection apart from the wire a test watches, so that wire never shows
    /// what the harness asked. The connection has closed by the time this returns, so no count of the hub's clients has
    /// it.
    pub(crate) fn ask<R: Request>(&self, request: R) -> client_core::Result<R::Reply> {
        let (transport, read, write) = byte_pipe();
        let serving = runtime::handle().spawn(hub::serve_stream(Arc::clone(&self.hub), CLIENT_KEY, read, write));
        let reply = Connection::over(transport).and_then(|connection| {
            connection.hello(Introduction::from("test-hub"))?;
            connection.call(request)
        });
        let _ = runtime::block_on(serving);
        reply
    }
}
