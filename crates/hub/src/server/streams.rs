use std::sync::Arc;

use protocol::client::{ApiError, ClientRequest, ErrorCode};
use tokio::sync::mpsc;
use tracing::Instrument as _;

use super::admit::Gate;
use super::counted::Counted;
use super::{Connection, Outgoing, dispatch};
use crate::hub::Hub;
use crate::spans;

/// Only started once this connection's key and hello have been accepted. A revoked client can have a request already
/// buffered, so check again as the request starts.
pub(super) fn serve(
    dialed: connection_iroh::Connection,
    hub: Arc<Hub>,
    connection: Arc<Connection>,
    gate: &Gate,
) -> impl Future<Output = ()> + use<> {
    let (greeting, revoked) = (gate.greeting(), gate.revoked());
    let handle = move |read: Result<ClientRequest, serde_json::Error>, id| {
        let (hub, connection, greeting, revoked) = (hub.clone(), connection.clone(), greeting.clone(), revoked.clone());
        async move {
            if *revoked.borrow() || *connection.closed.borrow() {
                return Err(ApiError::new(ErrorCode::Unavailable, "connection closed"));
            }
            let request = read.map_err(|error| hub.unsupported(Some(&error)))?;
            let _under_way = Counted::request(&hub);
            dispatch::handle(&hub, &connection, greeting, request)
                .instrument(spans::stream_request(connection.id, id))
                .await
        }
    };
    connection_rpc::serve(dialed, ClientRequest::route, handle)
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
