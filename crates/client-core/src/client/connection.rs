use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime};

use parking_lot::Mutex;
use protocol::client::listed::Listed;
use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, HubNotice, Request};
use protocol::event::SessionEvent;
use protocol::frame::{self, Invocation};
use protocol::model::{AttachmentId, DeviceId, SessionId};
use protocol::tail::{StreamDelta, Tail};
use protocol::terminal::{TerminalPicture, TerminalUpdate};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::error::{ClientError, Result};
use super::feed::Folding;
use super::frames::{end_connection, read_frames};
use super::sent_call::SentCall;
use super::subscribing::Channels;
use super::transport::{Closer, Transport};
use super::{commands, lines, queueing};

/// To carry on once a subscription ends, subscribe again from one past the last event's `seq`.
#[derive(Debug, Clone, PartialEq)]
pub enum SubscriptionItem {
    Event(Box<SessionEvent>),
    /// Replaces any streaming tail held so far.
    Tail(Tail),
    Delta(StreamDelta),
    Notice(Box<HubNotice>),
    Listed(Box<Listed>),
    Terminal(TerminalUpdate),
    TerminalPicture(Box<TerminalPicture>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// Its reader fell behind. Subscribing again on the same connection carries on.
    FellBehind,
    Disconnected,
}

/// Far more than a reader that keeps up ever has waiting. A subscription that fills it has fallen behind, and ends.
pub(super) const SUBSCRIPTION_CAPACITY: usize = 4096;

type PendingReply = flume::Sender<Result<ClientResponse>>;
type Waiting = (u64, flume::Receiver<Result<ClientResponse>>);

pub(super) struct Inner {
    pub(super) application: OnceLock<super::application::Application>,
    pub(super) writer: Option<Mutex<Box<dyn Write + Send>>>,
    pub(super) pending: Mutex<HashMap<u64, PendingReply>>,
    pub(super) file_saves: Arc<Semaphore>,
    pub(super) subscriptions: Mutex<Channels>,
    pub(super) lagged: Mutex<HashSet<u64>>,
    pub(super) next_id: AtomicU64,
    pub(super) disconnected: Mutex<bool>,
    pub(super) streams: OnceLock<()>,
    pub(super) durable: OnceLock<()>,
    pub(super) comment_ranges: OnceLock<()>,
    pub(super) hub_version: OnceLock<String>,
    pub(super) control_device: OnceLock<DeviceId>,
    pub(super) lasting: Mutex<Lasting>,
    /// Files this connection has added to a session or read back, so a prompt that carries one doesn't send its bytes.
    pub(super) given: Mutex<HashSet<(SessionId, AttachmentId)>>,
    pub(super) folding: Folding,
}

/// What a [`Hub`](crate::Hub)'s connections share, so it outlasts each one.
#[derive(Clone, Default)]
pub(crate) struct Lasting {
    pub(crate) recorder: Arc<crate::diagnostics::Recorder>,
    pub(super) running: Arc<commands::Running>,
    #[cfg(any(test, feature = "testing"))]
    pub(super) reads: Arc<commands::Running>,
    pub(super) lines: Arc<lines::Lines>,
    pub(super) marks: Arc<lines::Lines>,
    pub(super) queueing: Arc<queueing::Queueing>,
}

impl Inner {
    pub(super) fn new() -> Self {
        Self {
            application: OnceLock::new(),
            writer: None,
            pending: Mutex::new(HashMap::new()),
            // Match this connection's four transfer slots. A reconnect gets its own budget.
            file_saves: Arc::new(Semaphore::new(4)),
            subscriptions: Mutex::new(Channels::default()),
            lagged: Mutex::new(HashSet::new()),
            next_id: AtomicU64::new(1),
            disconnected: Mutex::new(false),
            hub_version: OnceLock::new(),
            streams: OnceLock::new(),
            durable: OnceLock::new(),
            comment_ranges: OnceLock::new(),
            control_device: OnceLock::new(),
            lasting: Mutex::default(),
            given: Mutex::default(),
            folding: Folding::default(),
        }
    }

    pub(super) fn send_only(&self, request: ClientRequest) -> Result<()> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.send(id, &self.invocation(request))
    }

    fn invocation(&self, request: ClientRequest) -> Invocation<ClientRequest> {
        let operation_id = self.durable.get().and_then(|()| request.operation_id(|| uuid::Uuid::new_v4().to_string()));
        Invocation { id: None, operation_id, request }
    }

    fn send(&self, id: u64, call: &Invocation<ClientRequest>) -> Result<()> {
        let Some(writer) = &self.writer else {
            return Err(rrpc::Error::Unsupported.into());
        };
        let request = Invocation { id: Some(id), operation_id: call.operation_id.clone(), request: &call.request };
        let line = frame::encode(&request).map_err(|e| ClientError::Unexpected(e.to_string()))?;
        if *self.disconnected.lock() {
            return Err(rrpc::Error::Disconnected.into());
        }
        // Writing to the hub only fails once it has gone, which the reader may not have found yet, so the connection
        // ends here.
        if writer.lock().write_all(&line).is_err() {
            end_connection(self);
            return Err(rrpc::Error::Disconnected.into());
        }
        Ok(())
    }
}

/// Dropping the last clone disconnects, which also ends its subscriptions.
#[derive(Clone)]
pub struct Connection {
    pub(super) inner: Arc<Inner>,
    pub(super) closer: Arc<Closer>,
}

impl Connection {
    pub(crate) async fn file_save_permit(&self) -> OwnedSemaphorePermit {
        let Ok(permit) = self.inner.file_saves.clone().acquire_owned().await else {
            unreachable!("the connection never closes this semaphore")
        };
        permit
    }

    pub(crate) fn network(&self) -> Option<crate::diagnostics::Network> {
        self.closer.network()
    }

    pub(super) fn hub_has_gone(&self, deadline: Instant) -> bool {
        self.closer.hub_has_gone(deadline)
    }

    pub fn hub_on_this_machine(&self) -> bool {
        self.closer.is_local()
    }

    pub fn over(transport: Transport) -> Result<Connection> {
        let Transport { reader, writer, closer } = transport;
        let inner = Inner { writer: Some(Mutex::new(writer)), ..Inner::new() };
        let connection = Self { inner: Arc::new(inner), closer: Arc::new(closer) };
        connection.read_control(reader)?;
        Ok(connection)
    }

    pub(super) fn read_control(&self, reader: Box<dyn std::io::Read + Send>) -> std::io::Result<()> {
        let for_reader = self.inner.clone();
        std::thread::Builder::new()
            .name("hub-client-reader".to_string())
            .spawn(move || read_frames(&for_reader, reader))?;
        Ok(())
    }

    pub(crate) fn share(&self, lasting: &Lasting) {
        *self.inner.lasting.lock() = lasting.clone();
    }

    pub(super) fn lasting(&self) -> Lasting {
        self.inner.lasting.lock().clone()
    }

    pub fn hub_version(&self) -> &str {
        self.inner.hub_version.get().map_or("", String::as_str)
    }

    /// The key this client dialed as. A JSON-only caller can omit its device from Hello.
    pub fn device(&self) -> Option<&DeviceId> {
        self.inner.application.get().map_or_else(|| self.inner.control_device.get(), |app| Some(app.device()))
    }

    /// Set before any request fails with [`rrpc::Error::Disconnected`], and every request fails that way from then on.
    pub fn is_disconnected(&self) -> bool {
        *self.inner.disconnected.lock()
    }

    /// A reply of another kind fails with [`ClientError::Unexpected`]. Each feed following this connection has taken
    /// in any record it carries by then.
    pub fn call<R: Request>(&self, request: R) -> Result<R::Reply> {
        self.call_until(request, None)
    }

    pub(super) fn call_until<R: Request>(&self, request: R, deadline: Option<Instant>) -> Result<R::Reply> {
        let call = self.inner.invocation(prepared(request));
        self.invoke::<R>(&call, deadline, false)
    }

    fn invoke<R: Request>(
        &self,
        call: &Invocation<ClientRequest>,
        deadline: Option<Instant>,
        retry: bool,
    ) -> Result<R::Reply> {
        let mut attempt = self.inner.lasting.lock().recorder.begin::<R>(retry);
        let result = self.exchange::<R>(call, deadline, attempt.as_mut().map(|a| &mut a.progress));
        if let (Some(attempt), Err(error)) = (&mut attempt, &result) {
            attempt.failed(error);
        }
        drop(attempt);
        result.inspect(|response| self.fold(response))
    }

    /// Keep this to send the same request again after a timeout or disconnect. A peer without durable retries can still
    /// take an ordinary call.
    pub fn prepare<R: Request>(&self, request: R) -> Option<Prepared<R>> {
        let call = self.inner.invocation(prepared(request));
        call.operation_id.as_ref()?;
        Some(Prepared {
            call,
            origin: Arc::downgrade(&self.closer),
            hub_key: self.closer.hub_key(),
            device: self.device().cloned(),
            attempted: std::sync::atomic::AtomicBool::new(false),
            made: SystemTime::now(),
            kind: std::marker::PhantomData,
        })
    }

    /// A reconnect must reach the same hub and must never silently downgrade the guarantee.
    pub fn call_prepared<R: Request>(&self, prepared: &Prepared<R>) -> Result<R::Reply> {
        self.try_call_prepared(prepared).unwrap_or_else(|| {
            Err(ClientError::Api(ApiError::new(ErrorCode::Unavailable, "this call can no longer be safely retried")))
        })
    }

    /// None means this connection cannot send it. The keeper can still hold the edit for a reconnect.
    pub(crate) fn try_call_prepared<R: Request>(&self, prepared: &Prepared<R>) -> Option<Result<R::Reply>> {
        let same_hub = prepared.origin.ptr_eq(&Arc::downgrade(&self.closer))
            || prepared.hub_key.as_ref().is_some_and(|key| self.closer.hub_key().as_ref() == Some(key));
        if self.inner.durable.get().is_none()
            || self.device() != prepared.device.as_ref()
            || !same_hub
            || !prepared.made.elapsed().is_ok_and(|age| age < protocol::rpc::RETRY_WINDOW)
        {
            return None;
        }
        let retry = prepared.attempted.swap(true, Ordering::Relaxed);
        Some(self.invoke::<R>(&prepared.call, None, retry))
    }

    /// Sends now, in order with what's sent after it, and waits for the reply only when asked, for a thread that
    /// can't wait, as a terminal's can't.
    pub(super) fn send_call<R: Request>(&self, request: R) -> Result<SentCall<R>> {
        let attempt = self.inner.lasting.lock().recorder.begin::<R>(false);
        let (_, reply) = self.send_waited(&self.inner.invocation(prepared(request)))?;
        Ok(SentCall::new(reply, self.clone(), attempt))
    }

    fn send_waited(&self, request: &Invocation<ClientRequest>) -> Result<Waiting> {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (reply_tx, reply_rx) = flume::bounded(1);
        // Before it's sent, so a reader that finishes after it was sent fails it, rather than leaving it to wait.
        self.inner.pending.lock().insert(id, reply_tx);
        match self.inner.send(id, request) {
            Ok(()) => Ok((id, reply_rx)),
            Err(error) if error.is_disconnected() => {
                self.disconnect();
                Err(error)
            }
            // It couldn't be encoded, which leaves the connection as it was.
            Err(e) => {
                self.inner.pending.lock().remove(&id);
                Err(e)
            }
        }
    }

    /// A reply that misses `deadline` ends the whole connection.
    pub(super) fn exchange_until(
        &self,
        request: &Invocation<ClientRequest>,
        deadline: Option<Instant>,
    ) -> Result<ClientResponse> {
        let (_, reply_rx) = self.send_waited(request)?;
        match deadline {
            None => reply_rx.recv().map_err(|_| rrpc::Error::Disconnected)?,
            Some(deadline) => match reply_rx.recv_deadline(deadline) {
                Ok(reply) => reply,
                Err(flume::RecvTimeoutError::Disconnected) => Err(rrpc::Error::Disconnected.into()),
                Err(flume::RecvTimeoutError::Timeout) => {
                    self.disconnect();
                    Err(rrpc::Error::Timeout.into())
                }
            },
        }
    }

    pub(crate) fn disconnect(&self) {
        self.closer.close();
        end_connection(&self.inner);
    }
}

pub(super) fn subscription_channel() -> (flume::Sender<SubscriptionItem>, flume::Receiver<SubscriptionItem>) {
    flume::bounded(SUBSCRIPTION_CAPACITY)
}

/// One logical operation. Its ID, payload and retry deadline never change.
pub struct Prepared<R> {
    call: Invocation<ClientRequest>,
    origin: std::sync::Weak<Closer>,
    hub_key: Option<String>,
    device: Option<DeviceId>,
    attempted: std::sync::atomic::AtomicBool,
    made: SystemTime,
    kind: std::marker::PhantomData<fn() -> R>,
}

fn prepared(request: impl Request) -> ClientRequest {
    let mut request = request.into_request();
    request.prepare_retry(|| uuid::Uuid::new_v4().to_string());
    request
}
