//! One authenticated application connection. The dialer owns its transport and reports how it ended.

use std::sync::{Arc, Weak};

use protocol::client::hub::{HubClient, HubStatus};
use protocol::model::DeviceId;
use rrpc::{Client, Error, Read, Result};

use super::connection::Inner;
use super::frames::end_connection;
use super::transport::Closer;
use super::{Connection, Ends, ProjectLink, Scheduled, Work};

pub(super) struct Application {
    failure: parking_lot::Mutex<Option<super::ClientError>>,
    pub(super) owner: Weak<Closer>,
    closed: flume::Receiver<()>,
    pub(super) signal: flume::Sender<()>,
}

impl Connection {
    /// Pass the version from the opening status read, or `None` when no stream has opened.
    /// The two keys come from the transport. The callback belongs to this connection alone,
    /// so a late close can't invalidate readers that have moved to a new connection.
    pub fn application(
        client: Client,
        hub_version: Option<String>,
        ends: impl Ends + 'static,
        schedule: fn(Work) -> std::io::Result<Scheduled>,
    ) -> Result<(Self, impl FnOnce(Error) + Send)> {
        let inner = Inner::new();
        if let Some(version) = hub_version {
            let _ = inner.hub_version.set(version);
        }
        Self::on_application(client, Closer(Box::new(ends)), schedule, inner)
    }

    // Goes at client protocol 7. Both transports have one owner, one set of readers and one lifetime.
    pub fn with_control(
        client: Client,
        control: super::Transport,
        schedule: fn(Work) -> std::io::Result<Scheduled>,
    ) -> super::Result<(Self, impl FnOnce(Error) + Send)> {
        let super::Transport { reader, writer, closer } = control;
        let inner = Inner { writer: Some(parking_lot::Mutex::new(writer)), ..Inner::new() };
        let (connection, ended) = Self::on_application(client, closer, schedule, inner)?;
        connection.read_control(reader)?;
        Ok((connection, ended))
    }

    fn on_application(
        client: Client,
        closer: Closer,
        schedule: fn(Work) -> std::io::Result<Scheduled>,
        inner: Inner,
    ) -> Result<(Self, impl FnOnce(Error) + Send)> {
        let closer = Arc::new(closer);
        let hub = closer.hub_key().ok_or(Error::Unauthorized)?;
        let device = DeviceId::from(closer.client_key().ok_or(Error::Unauthorized)?);
        let projects = ProjectLink::on(hub.into(), device.clone(), client.clone(), schedule);
        let (signal, disconnected) = flume::bounded(1);
        let application = Application {
            failure: parking_lot::Mutex::default(),
            closed: disconnected,
            signal,
            owner: Arc::downgrade(&closer),
        };
        let inner = Arc::new(Inner {
            seven: client.into(),
            device: device.into(),
            projects: projects.into(),
            application: Some(application),
            ..inner
        });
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
                    && let Some(link) = inner.projects.get()
                {
                    link.ended(true);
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
                && let Some(app) = &inner.application
            {
                *app.failure.lock() = Some(error);
                end_connection(&inner);
            }
        }
    }

    pub(crate) fn take_application_failure(&self) -> Option<super::ClientError> {
        self.inner.application.as_ref()?.failure.lock().take()
    }

    /// In-memory hubs attach their generated services after greeting the control pipe.
    #[cfg(any(test, feature = "testing"))]
    pub fn use_client_seven(&self, client: Client, schedule: fn(Work) -> std::io::Result<Scheduled>) -> Result<()> {
        let device = self.closer.client_key().ok_or(Error::Unauthorized)?;
        let link = ProjectLink::on("in-memory".into(), device.into(), client.clone(), schedule);
        self.inner.projects.set(link).map_err(|_| Error::Conflict)?;
        self.inner.seven.set(client).map_err(|_| Error::Conflict)
    }

    pub fn application_client(&self) -> Option<&Client> {
        self.inner.seven.get()
    }

    pub(crate) fn has_control(&self) -> bool {
        self.inner.writer.is_some()
    }

    /// An application connection can go away before any subscription has opened.
    pub(crate) fn application_closed(&self) -> Option<&flume::Receiver<()>> {
        self.inner.application.as_ref().map(|app| &app.closed)
    }

    /// Display counters and build on this connection. Stopping the hub uses the separate admin checks.
    pub fn status(&self) -> Result<Read<HubStatus, HubStatus>> {
        let client = self.application_client().ok_or(Error::Unsupported)?;
        Ok(HubClient::new(client.clone()).status())
    }
}
