//! What's pressed and new sizes go on to the terminal's worker before the next request is read, and a save of a tool
//! server is under way before then, so a cancel sent after it finds it. Whether a client is in use is taken in turn
//! too, so the last it said holds.

use std::sync::Arc;

use protocol::client::subscriptions::Subscribe;
use protocol::client::{ClientRequest, ClientResponse, HubFrame, ReplyOutcome};
use tokio::sync::mpsc;
use tracing::Instrument as _;

use super::Connection;
use super::subscribe::subscribe;
use crate::error::internal;
use crate::hub::{Counted, Hub};
use crate::spans;

type Queued = std::pin::Pin<Box<dyn Future<Output = Result<ClientResponse, protocol::client::ApiError>> + Send>>;

pub(super) enum Answering {
    Queued(Queued),
    OnATask(Result<Box<ClientRequest>, serde_json::Error>),
}

fn tagged<T: protocol::client::Reply>(
    queued: impl Future<Output = Result<T, protocol::client::ApiError>> + Send + 'static,
) -> Queued {
    Box::pin(async move { queued.await.map(T::tagged) })
}

/// Typing out of order isn't what was typed.
pub(super) async fn in_order(
    hub: &Arc<Hub>,
    connection: &Connection,
    request: Result<ClientRequest, serde_json::Error>,
) -> Answering {
    let queued = match request {
        Ok(ClientRequest::TerminalTyped(typed)) => hub.terminal_typed(typed).await.map(tagged),
        Ok(ClientRequest::TerminalFit(fit)) => hub.terminal_fit(fit).await.map(tagged),
        Ok(ClientRequest::ToolServerSave(save)) => {
            hub.tool_server_save(save, connection.closed.subscribe()).map(tagged)
        }
        Ok(ClientRequest::ClientInUse(said)) => {
            connection.in_use.set(said.in_use);
            Ok(tagged(async { Ok(()) }))
        }
        request => return Answering::OnATask(request.map(Box::new)),
    };
    Answering::Queued(queued.unwrap_or_else(|refused| Box::pin(async move { Err(refused) })))
}

struct InTurn {
    id: u64,
    subscribe: Subscribe,
    under_way: Counted,
}

/// One task takes them one at a time, in order, so a stop sent straight after its start can't leave it following. A
/// list a start queues goes before its reply, which a client takes to mean the hub has that level.
pub(super) struct Subscribes {
    queue: mpsc::UnboundedSender<InTurn>,
}

impl Subscribes {
    /// Its task ends once this is dropped and it has taken each one queued.
    pub(super) fn start(hub: &Arc<Hub>, connection: &Arc<Connection>) -> Self {
        let (queue, mut queued) = mpsc::unbounded_channel::<InTurn>();
        let (hub, connection) = (hub.clone(), connection.clone());
        tokio::spawn(async move {
            while let Some(InTurn { id, subscribe: asked, under_way }) = queued.recv().await {
                let span = spans::request(connection.id, id);
                let subscribed = subscribe(&hub, &connection, asked).instrument(span).await;
                drop(under_way);
                let outcome = ReplyOutcome::Response(ClientResponse::Subscribed(subscribed));
                // An error only means the connection has gone.
                let _ = connection.frames.send(HubFrame::Reply { id, outcome }.into()).await;
            }
        });
        Self { queue }
    }

    pub(super) async fn queue(&self, connection: &Connection, id: u64, asked: Subscribe, under_way: Counted) {
        if self.queue.send(InTurn { id, subscribe: asked, under_way }).is_err() {
            let error = internal("the task that takes the connection's subscriptions has ended");
            let _ = connection.frames.send(HubFrame::Reply { id, outcome: ReplyOutcome::Error(error) }.into()).await;
        }
    }
}
