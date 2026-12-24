//! One authenticated application connection. The dialer owns its transport and reports how it ended.

use std::sync::{Arc, Weak};
use std::time::Instant;

use parking_lot::Mutex;
use protocol::client::hub::{HubClient, HubStatus};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::{DeviceId, HubKey};
use rrpc::{Client, Error, Read, Result};
use rrpc_runtime::Channel;
pub use rrpc_views::{Scheduled, Work};
use tokio::runtime::Handle;

use super::connection::Inner;
use super::frames::end_connection;
use super::lists::Watches;
use super::transport::Closer;
use super::{Connection, Ends};

#[cfg(any(test, feature = "testing"))]
type Schedule = Arc<dyn Fn(Work) -> std::io::Result<Scheduled> + Send + Sync>;
#[cfg(any(test, feature = "testing"))]
type Drain = Box<dyn Fn(&[&str]) -> Work + Send + Sync>;

enum Scheduler {
    Runtime(Handle),
    #[cfg(any(test, feature = "testing"))]
    Custom(Schedule),
}

/// Activity belongs to its connection, which the hub retires on disconnect.
pub(crate) const UNWAITED_ON_QUIT: &[&str] = &["Connection.set_activity", "AgentCatalog.refresh"];

/// Only keys proved by the transport identify which cached lists can survive a reconnect.
#[derive(PartialEq, Eq)]
pub(super) struct Scope {
    hub: HubKey,
    device: DeviceId,
}

/// Startup and connection-specific calls stay on this wire even when the hub reconnects.
pub struct ApplicationChannel {
    pub(super) channel: Channel,
    pub(super) client: Client,
    #[cfg(any(test, feature = "testing"))]
    drain: Option<Drain>,
}

impl ApplicationChannel {
    pub fn new(channel: Channel) -> Self {
        Self {
            client: Client::new(protocol::client::v7::ClientToHub::spec(), channel.clone()),
            channel,
            #[cfg(any(test, feature = "testing"))]
            drain: None,
        }
    }

    pub fn status(&self) -> Read<HubStatus, HubStatus> {
        HubClient::new(self.client.clone()).status()
    }

    /// An in-memory adapter admits commands on its own channel.
    #[cfg(any(test, feature = "testing"))]
    pub fn with_drain(client: Client, drain: impl Fn(&[&str]) -> Work + Send + Sync + 'static) -> Self {
        let mut rpc = Self::new(client.into());
        rpc.drain = Some(Box::new(drain));
        rpc
    }
}

impl Drop for ApplicationChannel {
    fn drop(&mut self) {
        self.channel.end(Error::Disconnected);
    }
}

pub(super) struct Application {
    pub(super) scope: Arc<Scope>,
    pub(super) watches: Watches,
    pub(super) rpc: ApplicationChannel,
    start: Scheduler,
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
    fn new(scope: Scope, rpc: ApplicationChannel, start: Scheduler) -> Self {
        Self { scope: Arc::new(scope), watches: Watches::default(), rpc, start, lifetime: None }
    }

    pub(super) fn device(&self) -> &DeviceId {
        &self.scope.device
    }

    pub(super) fn client_until<C: From<Client>>(&self, deadline: Instant) -> C {
        C::from(self.rpc.client.clone().until(deadline))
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
        rpc: ApplicationChannel,
        hub_version: Option<String>,
        ends: impl Ends + 'static,
        runtime: Handle,
    ) -> Result<(Self, impl FnOnce(Error) + Send)> {
        let inner = Inner::new();
        if let Some(version) = hub_version {
            let _ = inner.hub_version.set(version);
        }
        Self::on_application(rpc, Closer(Box::new(ends)), Scheduler::Runtime(runtime), inner)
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
        let rpc = ApplicationChannel::new(client.into());
        Self::on_application(rpc, Closer(Box::new(ends)), Scheduler::Custom(Arc::new(schedule)), inner)
    }

    // Goes at client protocol 7. Both transports have one owner, one set of readers and one lifetime.
    pub fn with_control(
        rpc: ApplicationChannel,
        control: super::Transport,
        runtime: Handle,
    ) -> super::Result<(Self, impl FnOnce(Error) + Send)> {
        let super::Transport { reader, writer, closer } = control;
        let inner = Inner { writer: Some(parking_lot::Mutex::new(writer)), ..Inner::new() };
        let (connection, ended) = Self::on_application(rpc, closer, Scheduler::Runtime(runtime), inner)?;
        connection.read_control(reader)?;
        Ok((connection, ended))
    }

    fn on_application(
        rpc: ApplicationChannel,
        closer: Closer,
        start: Scheduler,
        inner: Inner,
    ) -> Result<(Self, impl FnOnce(Error) + Send)> {
        let closer = Arc::new(closer);
        let hub = HubKey::from(closer.hub_key().ok_or(Error::Unauthorized)?);
        let device = DeviceId::from(closer.client_key().ok_or(Error::Unauthorized)?);
        let mut application = Application::new(Scope { hub, device }, rpc, start);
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
        self.set_application(ApplicationChannel::new(client.into()), Scheduler::Custom(Arc::new(schedule)))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn use_client_seven_on(&self, rpc: ApplicationChannel, runtime: Handle) -> Result<()> {
        self.set_application(rpc, Scheduler::Runtime(runtime))
    }

    #[cfg(any(test, feature = "testing"))]
    fn set_application(&self, rpc: ApplicationChannel, start: Scheduler) -> Result<()> {
        let device = self.closer.client_key().ok_or(Error::Unauthorized)?.into();
        let application = Application::new(Scope { hub: "in-memory".into(), device }, rpc, start);
        self.inner.application.set(application).map_err(|_| Error::Conflict)
    }

    /// Captures admitted outgoing rRPC commands on this connection, skipping connection-only
    /// reports such as activity. Retains this connection only until the returned drain ends or drops.
    /// Completion means each attempt ended, not that the hub applied it.
    pub fn drain_commands(&self) -> Option<Work> {
        let rpc = &self.inner.application.get()?.rpc;
        #[cfg(any(test, feature = "testing"))]
        if let Some(drain) = &rpc.drain {
            return Some(self.keep_alive(drain(UNWAITED_ON_QUIT)));
        }
        Some(self.keep_alive(rpc.channel.drain_commands_except(UNWAITED_ON_QUIT)))
    }

    fn keep_alive(&self, drain: impl Future<Output = ()> + Send + 'static) -> Work {
        let connection = self.clone();
        Box::pin(async move {
            drain.await;
            drop(connection);
        })
    }

    pub fn has_application(&self) -> bool {
        self.inner.application.get().is_some()
    }

    /// Only for operations that belong to this connection. Use [`crate::Hub::client`] across redials.
    pub fn application_client<C: From<Client>>(&self) -> Option<C> {
        self.inner.application.get().map(|app| C::from(app.rpc.client.clone()))
    }

    pub(in crate::client) fn ready_application(&self) -> Result<&Application> {
        if self.is_disconnected() {
            return Err(Error::Disconnected);
        }
        self.inner.application.get().ok_or(Error::Unsupported)
    }

    /// Run a finite read on the application's executor. The caller and the exchange share one deadline.
    pub(super) fn snapshot<C: From<Client>, S, F>(&self, start: impl FnOnce(C) -> F) -> Result<S>
    where
        S: Send + 'static,
        F: Future<Output = Result<S>> + Send + 'static,
    {
        let until = Instant::now() + INITIAL_READ;
        let application = self.ready_application()?;
        let read = start(application.client_until(until));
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
        Ok(self.inner.application.get().ok_or(Error::Unsupported)?.rpc.status())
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
        let pending = call(app.rpc.client.clone()).enqueue()?;
        let (send, answer) = flume::bounded(1);
        let task = app.schedule(Box::pin(async move {
            let _ = send.try_send(pending.await);
        }))?;
        Ok((task, answer))
    }
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Waker};

    use rrpc_runtime::{Limits, Pipe, Transport};
    use tokio::sync::Notify;

    use super::*;
    use crate::hub::Kept;
    use crate::stand_in_hub::Device;

    struct Held(Arc<Notify>);

    impl Transport for Held {
        fn peer(&self) -> Vec<u8> {
            b"hub".to_vec()
        }

        fn open(&self) -> rrpc::Task<'_, Pipe> {
            Box::pin(async {
                self.0.notified().await;
                Err(Error::Disconnected)
            })
        }
    }

    #[tokio::test]
    async fn startup_and_selected_clients_share_capacity_and_drain_before_records() {
        let release = Arc::new(Notify::new());
        let channel = Channel::new(Held(release.clone()), Limits { calls: 1, ..Limits::default() });
        let rpc = ApplicationChannel::new(channel);
        let startup = HubClient::new(rpc.client.clone());
        let (connection, ended) = Connection::application(rpc, None, Device, Handle::current()).unwrap();
        let current = connection.application_client::<HubClient>().unwrap();
        assert!(startup.as_ref().same_session(current.as_ref()));

        let kept = Arc::new(Kept::new());
        let api = crate::Hub::of(kept.clone()).client::<HubClient>();
        {
            let mut opening = std::pin::pin!(startup.status().snapshot());
            assert!(opening.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
        }
        assert!(matches!(api.restart().enqueue(), Err(Error::Disconnected)));
        kept.connected(&connection);
        drop(api.restart().enqueue().unwrap());
        assert!(matches!(startup.restart().enqueue(), Err(Error::Overloaded)));

        let mut drain = connection.drain_commands().unwrap();
        assert!(drain.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
        release.notify_one();
        waiting::task::for_signal("the admitted command to finish", drain).await;

        ended(Error::Unauthorized);
        assert!(matches!(startup.restart().enqueue(), Err(Error::Unauthorized)));
        assert!(matches!(api.restart().enqueue(), Err(Error::Unauthorized)));
    }
}
