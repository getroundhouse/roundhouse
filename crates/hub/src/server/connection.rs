//! Serving clients over iroh. Control stays ordered while independent calls can finish in either order.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use protocol::client::{ClientRequest, HubFrame, ReplyOutcome};
use protocol::dialing::ClientProtocol;
use protocol::frame;
use rrpc_iroh::Iroh;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{Notify, OwnedSemaphorePermit, mpsc, watch};
use tracing::{Instrument as _, debug};

use super::dispatch;
use super::hello::{Greeting, HelloAction, HelloState};
use super::in_order::{Answering, Subscribes, in_order};
use super::subscribing::Served;
use crate::hub::{Counted, Hub, InUse};
use crate::incoming::AdmittedClient;
use crate::spans;

static NEXT_CONNECTION: AtomicU64 = AtomicU64::new(0);

/// Bounded, so a client that stops reading holds back only its own subscriptions.
const CONNECTION_QUEUE: usize = 1024;

pub(super) struct Connection {
    pub(super) id: u64,
    pub(super) feeds: std::sync::OnceLock<connection_rpc::feeds::Feeds>,
    pub(super) frames: mpsc::Sender<Outgoing>,
    /// Each ended as it's dropped, which happens as the connection does.
    pub(super) subscriptions: Mutex<HashMap<u64, Served>>,
    /// True once the connection has closed, so a request that only waits, with nothing to carry on with, can stop.
    pub(super) closed: Arc<watch::Sender<bool>>,
    pub(super) closer: Closer,
    /// Whether someone could be working in the client, which holds back a hub that updates itself.
    pub(super) in_use: InUse,
}

/// No frame tells a client that one subscription has ended, so the hub closes the connection, and the client follows
/// everything again. What feeds a subscription holds this rather than the connection, which would keep its
/// subscriptions alive.
#[derive(Clone, Default)]
pub(super) struct Closer(Arc<Notify>);

impl Closer {
    pub(super) fn close(&self) {
        self.0.notify_one();
    }

    async fn closing(&self) {
        self.0.notified().await;
    }
}

/// What it holds until written, as a terminal's follower holds its room for its next frame.
#[derive(Debug)]
pub(super) struct Outgoing {
    pub(super) frame: HubFrame,
    pub(super) written: Option<OwnedSemaphorePermit>,
}

impl From<HubFrame> for Outgoing {
    fn from(frame: HubFrame) -> Self {
        Self { frame, written: None }
    }
}

enum Ending {
    /// It closed, sent something unreadable, or was refused, or the hub closed it. What's queued for it is still sent.
    Closed,
    /// Its device was revoked, so nothing more is sent.
    Revoked,
}

pub(crate) async fn serve_dialed(
    hub: &Arc<Hub>,
    client: &mut AdmittedClient,
    protocol: ClientProtocol,
    connection: &connection_iroh::Connection,
    (send, recv): (connection_iroh::SendStream, connection_iroh::RecvStream),
) {
    let versions = match protocol {
        ClientProtocol::V7 => {
            let transport = Iroh::new(connection.clone()).with_accepted((send, recv));
            let builder = super::rpc::builder(transport, client.endpoint, hub.client_commands.clone());
            return super::rpc::client(hub, client, connection, |router| builder.serve(router).start()).await;
        }
        // Goes at client protocol 8. Only the versioned ALPN for 6 fixes the JSON version before Hello.
        ClientProtocol::V6 => protocol::versions::Versions::only(6),
        // Goes at client protocol 7. The full range here and in serve_local would let a JSON Hello select 7.
        ClientProtocol::Legacy => crate::versions::CLIENTS,
    };
    let hello = HelloState::new(client, versions, Some(connection.clone()));
    serve_connection(hub.clone(), recv, send, hello).await;
}

/// Serves a client that connected while the hub was starting.
pub(crate) async fn serve_early(
    hub: &Arc<Hub>,
    client: &AdmittedClient,
    connection: &connection_iroh::Connection,
    early: super::Early,
) {
    super::rpc::client(hub, client, connection, |router| Ok(early.serve(router))).await;
}

pub(crate) async fn serve_local(
    hub: Arc<Hub>,
    read: impl AsyncRead + Unpin,
    write: impl AsyncWrite + Unpin + Send + 'static,
    client: &mut AdmittedClient,
) {
    let hello = HelloState::new(client, crate::versions::CLIENTS, None);
    serve_connection(hub, read, write, hello).await;
}

async fn serve_connection(
    hub: Arc<Hub>,
    read: impl AsyncRead + Unpin,
    write: impl AsyncWrite + Unpin + Send + 'static,
    mut hello: HelloState<'_>,
) {
    let (frames, queued) = mpsc::channel::<Outgoing>(CONNECTION_QUEUE);
    let mut writer = tokio::spawn(write_frames(write, queued));
    let id = NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed);
    let subscriptions = Mutex::new(HashMap::new());
    let connection = Arc::new(Connection {
        id,
        feeds: std::sync::OnceLock::new(),
        frames,
        subscriptions,
        closed: Arc::new(watch::Sender::new(false)),
        closer: Closer::default(),
        in_use: hub.updates.clients.connection(),
    });
    let revoked = hello.client.revoked();
    let mut revoking = revoked.clone();

    // Hello takes the dialed connection to serve independent streams.
    let dialed = hello.dialed.clone();
    let ending = tokio::select! {
        biased;
        Ok(_) = revoking.wait_for(|revoked| *revoked) => Ending::Revoked,
        ending = read_requests(&hub, &connection, &mut hello, BufReader::new(read), &revoked) => ending,
    };
    connection.closed.send_replace(true);
    connection.in_use.end();
    let revoked = match ending {
        Ending::Revoked => true,
        Ending::Closed => {
            // Let the writer drain queued replies unless the device is revoked while it isn't reading.
            drop(connection);
            tokio::select! {
                biased;
                Ok(_) = revoking.wait_for(|revoked| *revoked) => true,
                _ = &mut writer => false,
            }
        }
    };
    if revoked {
        // Close QUIC before releasing the writer. A clean end to the stream can hide the revocation.
        if let Some(dialed) = dialed {
            dialed.close(protocol::dialing::REVOKED.into(), b"revoked");
        }
        writer.abort();
    }
}

async fn read_requests<R>(
    hub: &Arc<Hub>,
    connection: &Arc<Connection>,
    hello: &mut HelloState<'_>,
    mut reader: R,
    revoked: &watch::Receiver<bool>,
) -> Ending
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    let mut line = Vec::new();
    // Dropped as the connection stops reading, which ends its task once it has taken each `Subscribe` read before.
    let subscribes = Subscribes::start(hub, connection);
    let mut calls = tokio::task::JoinSet::new();
    loop {
        line.clear();
        let read = tokio::select! {
            read = read_line(&mut reader, &mut line, frame::MAX_FRAME_BYTES) => read,
            () = connection.closer.closing() => return Ending::Closed,
        };
        // As well as around the whole connection, so a revoked device can't slip in a request that had already
        // arrived.
        if *revoked.borrow() {
            return Ending::Revoked;
        }
        if !read {
            return Ending::Closed;
        }
        let (request, operation_id) = match frame::read_invocation::<ClientRequest>(&line) {
            Ok(request) => request,
            Err(e) => {
                debug!(
                    name: "client.frame_unread",
                    kind = ?e.classify(),
                    column = e.column(),
                    "Closing a connection that sent a bad frame"
                );
                return Ending::Closed;
            }
        };
        let (asked, unreadable) = match request.request {
            Ok(asked) => (asked, None),
            Err(error) => (ClientRequest::Unknown, Some(error)),
        };
        let (outcome, close) = match hello.receive(hub.build(), asked, &connection.in_use) {
            HelloAction::Handle(handled) => {
                let read = unreadable.map_or(Ok(handled), Err);
                let mut greeting = hello.greeting();
                // Goes at client protocol 8. Client 6 negotiates durable retries in Hello.
                if hello.durable {
                    greeting.operation_id = operation_id;
                }
                answer(hub, connection, &subscribes, greeting, request.id, read).await;
                continue;
            }
            HelloAction::Answer(outcome) => {
                if let Some(dialed) = hello.dialed.take() {
                    let _ = connection.feeds.set(connection_rpc::feeds::Feeds::new(dialed.clone()));
                    let serving = super::streams::serve(dialed, hub.clone(), connection.clone(), hello);
                    calls.spawn(serving);
                }
                (outcome, false)
            }
            HelloAction::Refuse(outcome) => (outcome, true),
        };
        let _ = connection.frames.send(HubFrame::Reply { id: request.id, outcome }.into()).await;
        if close {
            return Ending::Closed;
        }
    }
}

/// One taken in order before the next request is read, and any other on its own task.
async fn answer(
    hub: &Arc<Hub>,
    connection: &Arc<Connection>,
    subscribes: &Subscribes,
    greeting: Greeting,
    id: u64,
    read: Result<ClientRequest, serde_json::Error>,
) {
    let (hub, connection) = (hub.clone(), connection.clone());
    // Then held by the request's task, so the count comes down however the request ends, even if the connection stops
    // reading before the task starts, as it can while typing waits for room at its worker.
    let under_way = Counted::request(&hub);
    let span = spans::request(connection.id, id);
    let answering = match read {
        Ok(ClientRequest::Subscribe(asked)) => {
            return subscribes.queue(&connection, id, asked, under_way).await;
        }
        read => in_order(&hub, &connection, read).instrument(span.clone()).await,
    };
    // A prompt read just before the client quits still runs. Each handler decides how long it needs the
    // connection. A project rename needs it until the writer admits the edit. See also `ToolServerSave`.
    tokio::spawn(
        async move {
            let answered = match answering {
                Answering::Queued(queued) => queued.await,
                Answering::OnATask(Ok(request)) => dispatch::handle(&hub, &connection, greeting, *request).await,
                Answering::OnATask(Err(error)) => Err(hub.unsupported(Some(&error))),
            };
            let outcome = match answered {
                Ok(response) => ReplyOutcome::Response(response),
                Err(error) => ReplyOutcome::Error(error),
            };
            drop(under_way);
            let _ = connection.frames.send(HubFrame::Reply { id, outcome }.into()).await;
        }
        .instrument(span),
    );
}

/// Reads one line into `line`. False once there's nothing more to read: the connection closed or failed, or the line
/// was too long.
async fn read_line<R>(reader: &mut R, line: &mut Vec<u8>, limit: usize) -> bool
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    let mut limited = reader.take(limit as u64 + 1);
    let read = limited.read_until(b'\n', line).await;
    matches!(read, Ok(n) if n > 0 && line.len() <= limit)
}

/// Writes and flushes each queued frame, and only then lets go of what each holds.
async fn write_frames<W: AsyncWrite + Unpin>(mut write: W, mut queued: mpsc::Receiver<Outgoing>) {
    while let Some(Outgoing { frame, written }) = queued.recv().await {
        let Ok(line) = frame::encode(&frame) else { continue };
        // Flushed each time, so a reply isn't held back until the next.
        if write.write_all(&line).await.is_err() || write.flush().await.is_err() {
            return;
        }
        drop(written);
    }
    // Says it's finished, so the other end tells a close from a connection that was cut.
    let _ = write.shutdown().await;
}
