use std::sync::Arc;

use client_core::{Connection, Introduction};
use protocol::client::Request;
use protocol::client::transcripts::{Search, SearchOutcome, TranscriptsClient};

use crate::harness::TestHub;
use crate::pipe::byte_pipe;
use crate::runtime;
use crate::wire::CLIENT_KEY;

impl TestHub {
    /// Hold an earlier search at the handler. Require a successful search when released so
    /// a later search reaching its deadline cannot pass for cancellation.
    pub fn hold_search(&self, hub: &client_core::Hub) -> impl FnOnce() + use<> {
        let held = self.wire().hold_next_seven_handler("Transcripts.search");
        let client: TranscriptsClient = hub.client();
        let search = Search { query: "plan".into(), scope: protocol::client::log::TranscriptScope::default() };
        let pending = client.search(search).enqueue().unwrap_or_else(|e| panic!("admit the earlier search: {e}"));
        waiting::thread::wait("the earlier search at the handler", || held.held() == 1);
        move || {
            assert_eq!(held.held(), 1);
            held.let_go();
            let outcome = pending.wait();
            assert!(matches!(outcome, Ok(SearchOutcome::Found { .. })), "{outcome:?}");
        }
    }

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
