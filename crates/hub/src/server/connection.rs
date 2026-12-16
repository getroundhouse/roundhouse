//! Serving clients over iroh. Control stays ordered while independent calls can finish in either order.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use admit::{Admit, Gate, Greeting};
use parking_lot::Mutex;
use protocol::client::{ClientRequest, HubFrame, Outcome, ReplyOutcome};
use protocol::dialing::{DevicePaired, PAIR_ALPN, PairRequest};
use protocol::frame;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{Notify, OwnedSemaphorePermit, mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{Instrument as _, debug, warn};

use super::counted::Counted;
use super::in_order::{Answering, Subscribes, in_order};
use super::subscribing::Served;
use super::{admit, dispatch};
use crate::hub::{Hub, InUse};
use crate::spans;
use crate::worker_dial::{Arrived, Endpoint};

/// How many events a page a subscriber is fed holds at most, up to [`protocol::client::log::ReadLimit::BYTES`].
pub(crate) const PUMP_PAGE_EVENTS: u32 = 256;

static NEXT_CONNECTION: AtomicU64 = AtomicU64::new(0);

/// Bounded, so a client that stops reading holds back only its own subscriptions.
const CONNECTION_QUEUE: usize = 1024;

/// How long a client that has dialed over iroh has to open its stream, which a client does as it connects.
const STREAM_WITHIN: Duration = Duration::from_secs(10);

/// How long a device that's pairing has, from connecting, to say its code and be answered.
const PAIR_WITHIN: Duration = Duration::from_secs(10);

/// How long the hub gives a client that's been served to close its end, which it does once it has read the last
/// of what the hub sent, before the hub closes it, so that last isn't cut off.
const CLOSED_WITHIN: Duration = Duration::from_secs(1);

/// What the hub closes a connection with when the device it belongs to is revoked, as QUIC's application error code.
const REVOKED: u32 = 3;

/// Serves each client the hub's endpoints admitted by its key, and pairs each device that asks to, each on its own
/// task.
pub(crate) async fn accept_dialed_clients(hub: Arc<Hub>, mut arrived: mpsc::UnboundedReceiver<Arrived>) {
    while let Some(Arrived { connection, endpoint }) = arrived.recv().await {
        if connection.alpn() == PAIR_ALPN {
            tokio::spawn(pair_dialed(hub.clone(), connection));
        } else {
            tokio::spawn(serve_dialed(hub.clone(), connection, endpoint));
        }
    }
}

/// Admit the first stream by key. Its hello can enable additional streams until it ends or the key is revoked.
async fn serve_dialed(hub: Arc<Hub>, connection: connection_iroh::Connection, endpoint: Endpoint) {
    let Ok(Ok((send, recv))) = tokio::time::timeout(STREAM_WITHIN, connection.accept_bi()).await else {
        connection.close(0u32.into(), b"no stream opened");
        return;
    };
    let Ok((link, revoke)) = hub.admit_listed(&connection_iroh::remote_key(&connection)).await else {
        connection.close(protocol::dialing::NOT_LISTED.into(), b"not listed");
        return;
    };
    // Held here, so whether the connection was revoked is known once it has been served.
    let revoked = revoke.clone();
    let mut gate = Gate::dialed(&hub, link, revoke, endpoint);
    gate.dialed = Some(connection.clone());
    serve_connection(hub.clone(), recv, send, gate).await;
    if *revoked.borrow() {
        connection.close(REVOKED.into(), b"revoked");
        return;
    }
    let _ = tokio::time::timeout(CLOSED_WITHIN, connection.closed()).await;
    connection.close(0u32.into(), b"served");
}

/// Lists the key a device's connection proved, if the pairing code it says is live. The code alone admits it: its key
/// is on no list yet, and this is the only ALPN the endpoint takes for such a key.
async fn pair_dialed(hub: Arc<Hub>, connection: connection_iroh::Connection) {
    let key = connection_iroh::remote_key(&connection);
    // Held until it's answered, so connections that never say a code can't use up the hub's descriptors.
    let Ok(_unproven) = hub.remote.pairing.clone().try_acquire_owned() else {
        connection.close(0u32.into(), b"too many are pairing");
        return;
    };
    // The time allowed limits only what a device that never says its code can hold up, which is reading its request.
    // Once it has one, pairing it is all or nothing, so a device that's listed is never told it wasn't, because of a
    // clock.
    let asked = tokio::time::timeout(PAIR_WITHIN, async {
        let (send, mut recv) = connection.accept_bi().await.map_err(|e| e.to_string())?;
        let request: PairRequest = connection_iroh::read_frame(&mut recv).await.map_err(|e| e.to_string())?;
        Ok::<_, String>((send, request))
    })
    .await;
    match asked {
        Ok(Ok((mut send, request))) => {
            let outcome = match hub.pair_by_key(&request.code, &request.device_name, &key).await {
                Ok(device) => Outcome::Response(DevicePaired { device_id: device.id }),
                Err(refused) => Outcome::Error(refused),
            };
            let answered = tokio::time::timeout(PAIR_WITHIN, async {
                connection_iroh::write_frame(&mut send, &outcome).await.map_err(|e| e.to_string())?;
                let _ = send.finish();
                // So the device reads the answer before the connection closes.
                let _ = tokio::time::timeout(CLOSED_WITHIN, send.stopped()).await;
                Ok::<_, String>(())
            })
            .await;
            if !matches!(answered, Ok(Ok(()))) {
                warn!(name: "device.pairing_unanswered", "A device that paired wasn't told so");
            }
        }
        Ok(Err(e)) => warn!(name: "device.pairing_failed", error = %e, "A device's pairing didn't finish"),
        Err(_) => warn!(name: "device.pairing_late", "A device said no code within the time allowed"),
    }
    connection.close(0u32.into(), b"done");
}

pub(super) struct Connection {
    pub(super) id: u64,
    pub(super) access: crate::hub::projects::ProjectAccess,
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

/// Serves the client protocol over a stream from a client on the hub's machine, which says its device in its hello, as
/// the loopback endpoint serves one it admits by `key`. One whose key isn't listed is closed at once, and revoking the
/// key closes it.
pub async fn serve_stream(
    hub: Arc<Hub>,
    key: &str,
    read: impl AsyncRead + Unpin,
    write: impl AsyncWrite + Unpin + Send + 'static,
) {
    let Ok((link, revoke)) = hub.admit_listed(key).await else { return };
    let gate = Gate::dialed(&hub, link, revoke, Endpoint::Loopback);
    serve_connection(hub, read, write, gate).await;
}

pub(super) async fn serve_connection(
    hub: Arc<Hub>,
    read: impl AsyncRead + Unpin,
    write: impl AsyncWrite + Unpin + Send + 'static,
    mut gate: Gate,
) {
    let (frames, queued) = mpsc::channel::<Outgoing>(CONNECTION_QUEUE);
    let mut writer = tokio::spawn(write_frames(write, queued));
    let closed = Arc::new(watch::Sender::new(false));
    let id = NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed);
    let subscriptions = Mutex::new(HashMap::new());
    let connection = Arc::new(Connection {
        id,
        access: crate::hub::projects::ProjectAccess { key: gate.link().device_id.clone(), revoked: gate.revoked() },
        feeds: std::sync::OnceLock::new(),
        frames,
        subscriptions,
        closed: closed.clone(),
        closer: Closer::default(),
        in_use: hub.updates.clients.connection(),
    });
    let revoked = gate.revoked();
    let mut revoking = revoked.clone();

    let serving = serve_requests(&hub, connection, &mut gate, BufReader::new(read), &revoked, &mut writer);
    // Around everything the connection does, so revoking closes it however it's waiting: on the device to send, on
    // room to queue a reply, or on a device that has stopped reading to take what's queued.
    let revoked = tokio::select! {
        biased;
        Ok(_) = revoking.wait_for(|revoked| *revoked) => true,
        ending = serving => matches!(ending, Ending::Revoked),
    };
    closed.send_replace(true);
    if revoked {
        // Nothing more is sent, and the stream closes as its halves are dropped.
        writer.abort();
    }
    hub.device_disconnected(gate.link()).await;
    // Last, so it stops counting among the hub's clients once everything else is done.
    drop(gate);
}

/// Serves requests until the connection ends, then, unless its device was revoked, sends what's queued, such as the
/// error for a version mismatch.
async fn serve_requests<R>(
    hub: &Arc<Hub>,
    connection: Arc<Connection>,
    gate: &mut Gate,
    reader: R,
    revoked: &watch::Receiver<bool>,
    writer: &mut JoinHandle<()>,
) -> Ending
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    let ending = read_requests(hub, &connection, gate, reader, revoked).await;
    connection.closed.send_replace(true);
    connection.in_use.end();
    // The writer finishes once nothing can queue a frame, and this is one thing that can.
    drop(connection);
    if let Ending::Closed = ending {
        let _ = writer.await;
    }
    ending
}

async fn read_requests<R>(
    hub: &Arc<Hub>,
    connection: &Arc<Connection>,
    gate: &mut Gate,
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
        let (outcome, close) = match gate.admit(hub, asked) {
            Admit::Handle(handled) => {
                let read = unreadable.map_or(Ok(handled), Err);
                let mut greeting = gate.greeting();
                // Goes at client protocol 8 if 7 requires operation IDs. A client on 6 can omit them.
                if gate.durable {
                    greeting.operation_id = operation_id;
                }
                answer(hub, connection, &subscribes, greeting, request.id, read).await;
                continue;
            }
            Admit::Answer(outcome) => {
                if let Some(dialed) = gate.dialed.take() {
                    let _ = connection.feeds.set(connection_rpc::feeds::Feeds::new(dialed.clone()));
                    let serving = super::streams::serve(dialed, hub.clone(), connection.clone(), gate);
                    calls.spawn(serving);
                }
                (outcome, false)
            }
            Admit::Refuse(outcome) => (outcome, true),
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
    // On a spawned task, which outlasts the connection, so a request the hub has read is carried out whether or not
    // its client is still there, as a prompt sent just before a client quits is. A save of a tool server lets go of
    // itself instead while its server is asked, as `ToolServerSave` says.
    tokio::spawn(
        async move {
            let answered = match answering {
                Answering::Queued(queued) => queued.await,
                Answering::OnATask(Ok(request)) => dispatch::handle(&hub, &connection, greeting, request).await,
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
