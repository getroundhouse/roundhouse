//! One authenticated application connection. The dialer owns its transport and reports how it ended.

use std::pin::Pin;
use std::sync::{Arc, Weak};
use std::time::Instant;

use parking_lot::Mutex;
use protocol::client::hub::{HubClient, HubStatus};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::{DeviceId, HubKey};
use rrpc::{Client, Error, Read, Result};
use tokio::runtime::Handle;

use super::connection::Inner;
use super::frames::end_connection;
use super::lists::Watches;
use super::transport::Closer;
use super::{Connection, Ends};

/// Runs futures submitted by a connection on the client's runtime. Dropping the handle cancels the wait.
pub type Work = Pin<Box<dyn Future<Output = ()> + Send>>;
pub type Scheduled = Box<dyn Send + Sync>;
#[cfg(any(test, feature = "testing"))]
type Schedule = Arc<dyn Fn(Work) -> std::io::Result<Scheduled> + Send + Sync>;
type Drain = Arc<dyn Fn(&[&str]) -> Work + Send + Sync>;

enum Scheduler {
    Runtime(Handle),
    #[cfg(any(test, feature = "testing"))]
    Custom(Schedule),
}

/// Activity belongs to its connection, which the hub retires on disconnect.
pub(crate) const UNWAITED_ON_QUIT: &[&str] = &["Connection.set_activity"];

/// Only keys proved by the transport identify which cached lists can survive a reconnect.
#[derive(PartialEq, Eq)]
pub(super) struct Scope {
    hub: HubKey,
    device: DeviceId,
}

/// Owns the client, authenticated identity, scheduler and attached readers for Client 7.
pub(super) struct Application {
    pub(super) scope: Arc<Scope>,
    pub(super) watches: Watches,
    pub(super) client: Client,
    start: Scheduler,
    drain: Drain,
    // In-memory generated services close through their control pipe.
    lifetime: Option<Lifetime>,
}

struct Lifetime {
    failure: Mutex<Option<super::ClientError>>,
    owner: Weak<Closer>,
    closed: flume::Receiver<()>,
    signal: flume::Sender<()>,
}

impl Application {
    fn new(scope: Scope, client: Client, start: Scheduler, drain: Drain) -> Self {
        Self { scope: Arc::new(scope), watches: Watches::default(), client, start, drain, lifetime: None }
    }

    pub(super) fn device(&self) -> &DeviceId {
        &self.scope.device
    }

    pub(in crate::client) fn client(&self, deadline: Instant) -> Client {
        self.client.clone().until(deadline)
    }

    #[cfg_attr(
        not(any(test, feature = "testing")),
        expect(clippy::unnecessary_wraps, reason = "custom test schedulers may fail")
    )]
    pub(super) fn schedule(&self, work: Work) -> Result<Scheduled> {
        match &self.start {
            Scheduler::Runtime(runtime) => Ok(Box::new(crate::runtime::spawn_owned(runtime, work))),
            #[cfg(any(test, feature = "testing"))]
            Scheduler::Custom(start) => start(work).map_err(|_| Error::Internal),
        }
    }

    #[cfg_attr(
        not(any(test, feature = "testing")),
        expect(clippy::unnecessary_wraps, reason = "custom test schedulers have no runtime")
    )]
    pub(in crate::client) fn runtime(&self) -> Option<&Handle> {
        match &self.start {
            Scheduler::Runtime(runtime) => Some(runtime),
            #[cfg(any(test, feature = "testing"))]
            Scheduler::Custom(_) => None,
        }
    }

    pub(super) fn close_transport(&self) {
        if let Some(lifetime) = &self.lifetime {
            if let Some(owner) = lifetime.owner.upgrade() {
                owner.close();
            }
            let _ = lifetime.signal.try_send(());
        }
    }
}

impl Connection {
    /// Pass the version from the opening status read, or `None` when no stream has opened.
    /// The two keys come from the transport. The callback belongs to this connection alone,
    /// so a late close can't invalidate readers that have moved to a new connection.
    pub fn application(
        client: Client,
        hub_version: Option<String>,
        ends: impl Ends + 'static,
        runtime: Handle,
        drain: impl Fn(&[&str]) -> Work + Send + Sync + 'static,
    ) -> Result<(Self, impl FnOnce(Error) + Send)> {
        let inner = Inner::new();
        if let Some(version) = hub_version {
            let _ = inner.hub_version.set(version);
        }
        Self::on_application(client, Closer(Box::new(ends)), Scheduler::Runtime(runtime), Arc::new(drain), inner)
    }

    /// Test helper for fake links that drive scheduled futures manually without a Tokio runtime.
    #[cfg(any(test, feature = "testing"))]
    pub fn application_with_scheduler(
        client: Client,
        hub_version: Option<String>,
        ends: impl Ends + 'static,
        schedule: impl Fn(Work) -> std::io::Result<Scheduled> + Send + Sync + 'static,
    ) -> Result<(Self, impl FnOnce(Error) + Send)> {
        let inner = Inner::new();
        if let Some(version) = hub_version {
            let _ = inner.hub_version.set(version);
        }
        Self::on_application(
            client,
            Closer(Box::new(ends)),
            Scheduler::Custom(Arc::new(schedule)),
            Arc::new(|_| Box::pin(std::future::ready(()))),
            inner,
        )
    }

    // Goes at client protocol 7. Both transports have one owner, one set of readers and one lifetime.
    pub fn with_control(
        client: Client,
        control: super::Transport,
        runtime: Handle,
        drain: impl Fn(&[&str]) -> Work + Send + Sync + 'static,
    ) -> super::Result<(Self, impl FnOnce(Error) + Send)> {
        let super::Transport { reader, writer, closer } = control;
        let inner = Inner { writer: Some(parking_lot::Mutex::new(writer)), ..Inner::new() };
        let (connection, ended) =
            Self::on_application(client, closer, Scheduler::Runtime(runtime), Arc::new(drain), inner)?;
        connection.read_control(reader)?;
        Ok((connection, ended))
    }

    fn on_application(
        client: Client,
        closer: Closer,
        start: Scheduler,
        drain: Drain,
        inner: Inner,
    ) -> Result<(Self, impl FnOnce(Error) + Send)> {
        let closer = Arc::new(closer);
        let hub = HubKey::from(closer.hub_key().ok_or(Error::Unauthorized)?);
        let device = DeviceId::from(closer.client_key().ok_or(Error::Unauthorized)?);
        let mut application = Application::new(Scope { hub, device }, client, start, drain);
        let (signal, disconnected) = flume::bounded(1);
        application.lifetime =
            Some(Lifetime { failure: Mutex::default(), closed: disconnected, signal, owner: Arc::downgrade(&closer) });
        let inner = Arc::new(Inner { application: application.into(), ..inner });
        let connection = Self { inner, closer };
        let ended = connection.application_ended();
        Ok((connection, ended))
    }

    /// Neither the wire observer nor a pending activity receipt keeps a connection open.
    pub(crate) fn application_ended(&self) -> impl FnOnce(Error) + Send + use<> {
        let ended = Arc::downgrade(&self.inner);
        move |reason| {
            if let Some(inner) = ended.upgrade() {
                if reason == Error::Unauthorized
                    && let Some(application) = inner.application.get()
                {
                    application.ended(true);
                }
                end_connection(&inner);
            }
        }
    }

    /// A credential prompt can outlive the connection that asked for it.
    pub fn application_failed(&self) -> impl FnOnce(super::ClientError) + Send + use<> {
        let current = Arc::downgrade(&self.inner);
        move |error| {
            if let Some(inner) = current.upgrade()
                && let Some(lifetime) = inner.application.get().and_then(|app| app.lifetime.as_ref())
            {
                *lifetime.failure.lock() = Some(error);
                end_connection(&inner);
            }
        }
    }

    pub(crate) fn take_application_failure(&self) -> Option<super::ClientError> {
        self.inner.application.get()?.lifetime.as_ref()?.failure.lock().take()
    }

    /// In-memory hubs attach their generated services after greeting the control pipe.
    #[cfg(test)]
    pub(crate) fn use_client_seven(
        &self,
        client: Client,
        schedule: impl Fn(Work) -> std::io::Result<Scheduled> + Send + Sync + 'static,
    ) -> Result<()> {
        self.set_application(
            client,
            Scheduler::Custom(Arc::new(schedule)),
            Arc::new(|_| Box::pin(std::future::ready(()))),
        )
    }

    /// Attaches generated services, command draining, and the runtime handle together in tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn use_client_seven_with_drain(
        &self,
        client: Client,
        runtime: Handle,
        drain: impl Fn(&[&str]) -> Work + Send + Sync + 'static,
    ) -> Result<()> {
        self.set_application(client, Scheduler::Runtime(runtime), Arc::new(drain))
    }

    #[cfg(any(test, feature = "testing"))]
    fn set_application(&self, client: Client, start: Scheduler, drain: Drain) -> Result<()> {
        let device = self.closer.client_key().ok_or(Error::Unauthorized)?.into();
        let application = Application::new(Scope { hub: "in-memory".into(), device }, client, start, drain);
        self.inner.application.set(application).map_err(|_| Error::Conflict)
    }

    /// Captures admitted outgoing rRPC commands on this connection, skipping connection-only
    /// reports such as activity. Retains this connection only until the returned drain ends or drops.
    /// Completion means each attempt ended, not that the hub applied it.
    pub fn drain_commands(&self) -> Option<Work> {
        let drain = (self.inner.application.get()?.drain)(UNWAITED_ON_QUIT);
        let keep_alive = self.clone();
        Some(Box::pin(async move {
            drain.await;
            drop(keep_alive);
        }))
    }

    pub fn application_client(&self) -> Option<&Client> {
        self.inner.application.get().map(|app| &app.client)
    }

    pub(in crate::client) fn ready_application(&self) -> Result<&Application> {
        if self.is_disconnected() {
            return Err(Error::Disconnected);
        }
        self.inner.application.get().ok_or(Error::Unsupported)
    }

    /// Run a finite read on the application's executor. The caller and the exchange share one deadline.
    pub(super) fn snapshot<S, F>(&self, start: impl FnOnce(Client) -> F) -> Result<S>
    where
        S: Send + 'static,
        F: Future<Output = Result<S>> + Send + 'static,
    {
        let until = Instant::now() + INITIAL_READ;
        let application = self.ready_application()?;
        let read = start(application.client(until));
        let (send, recv) = flume::bounded(1);
        let _running = application.schedule(Box::pin(async move {
            let _ = send.try_send(read.await);
        }))?;
        recv.recv_deadline(until).map_err(|error| match error {
            flume::RecvTimeoutError::Timeout => Error::Timeout,
            flume::RecvTimeoutError::Disconnected => Error::Disconnected,
        })?
    }

    pub(crate) fn has_control(&self) -> bool {
        self.inner.writer.is_some()
    }

    /// An application connection can go away before any subscription has opened.
    pub(crate) fn application_closed(&self) -> Option<&flume::Receiver<()>> {
        self.inner.application.get()?.lifetime.as_ref().map(|lifetime| &lifetime.closed)
    }

    /// Read or follow the hub's process details and activity on this connection.
    pub fn status(&self) -> Result<Read<HubStatus, HubStatus>> {
        let client = self.application_client().ok_or(Error::Unsupported)?;
        Ok(HubClient::new(client.clone()).status())
    }

    /// Enqueue a call only if the transport authenticated the intended hub.
    /// Keep the returned handle while waiting for the answer on the connection's executor.
    pub fn schedule_call<T: rrpc::Message>(
        &self,
        key: &HubKey,
        call: impl FnOnce(Client) -> rrpc::Command<T>,
    ) -> Result<(Scheduled, flume::Receiver<Result<T>>)> {
        let app = self.ready_application()?;
        if &app.scope.hub != key {
            return Err(Error::Unauthorized);
        }
        let pending = call(app.client.clone()).enqueue()?;
        let (send, answer) = flume::bounded(1);
        let task = app.schedule(Box::pin(async move {
            let _ = send.try_send(pending.await);
        }))?;
        Ok((task, answer))
    }
}
