use std::sync::Arc;

use protocol::client::{ApiError, ClientRequest, ErrorCode};
use tokio::sync::mpsc;
use tracing::Instrument as _;

use super::hello::HelloState;
use super::{Connection, Outgoing, dispatch};
use crate::hub::{Counted, Hub};
use crate::spans;

/// Only started once this connection's key and hello have been accepted. A revoked client can have a request already
/// buffered, so check again as the request starts.
pub(super) fn serve(
    dialed: connection_iroh::Connection,
    hub: Arc<Hub>,
    connection: Arc<Connection>,
    hello: &HelloState<'_>,
) -> impl Future<Output = ()> + use<> {
    let (greeting, revoked) = (hello.greeting(), hello.client.revoked());
    let durable = hello.durable;
    let server = hello.projects.map(|compression| {
        let server = super::projects::server(hub.clone(), connection.access.clone());
        (server, compression)
    });
    let handle = move |read: Result<protocol::frame::Invocation<ClientRequest>, serde_json::Error>, id| {
        let (hub, connection, greeting, revoked) = (hub.clone(), connection.clone(), greeting.clone(), revoked.clone());
        async move {
            if *revoked.borrow() || *connection.closed.borrow() {
                return Err(ApiError::new(ErrorCode::Unavailable, "connection closed"));
            }
            let mut greeting = greeting;
            let protocol::frame::Invocation { request, operation_id, .. } =
                read.map_err(|error| hub.unsupported(Some(&error)))?;
            greeting.operation_id = operation_id;
            let _under_way = Counted::request(&hub);
            dispatch::handle(&hub, &connection, greeting, request)
                .instrument(spans::stream_request(connection.id, id))
                .await
        }
    };
    async move {
        if durable {
            connection_rpc::serve_with(
                dialed,
                |call: &protocol::frame::Invocation<ClientRequest>| call.request.route(),
                handle,
                server.as_ref().map(|_| rrpc_iroh::PREFIX),
                move |send, recv| {
                    let server = server.clone();
                    async move {
                        if let Some((server, compression)) = server {
                            let _ = rrpc_iroh::serve_stream(server, send, recv, compression).await;
                        }
                    }
                },
            )
            .await;
        } else {
            // Goes at client protocol 8 if 7 requires operation IDs. Clients on 6 send bare requests.
            connection_rpc::serve(dialed, ClientRequest::route, move |read, id| {
                handle(read.map(|request| protocol::frame::Invocation { request, id: None, operation_id: None }), id)
            })
            .await;
        }
    }
}

impl Connection {
    /// A session's list, log, tail and changes share a stream. Workspace lists stay ahead of the Subscribe reply
    /// on the control stream.
    pub(super) fn feed(&self) -> mpsc::Sender<Outgoing> {
        self.feeds
            .get()
            .and_then(|feeds| feeds.open(16, |item: &Outgoing| &item.frame))
            .unwrap_or_else(|| self.frames.clone())
    }
}
