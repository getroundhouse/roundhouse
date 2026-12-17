use std::sync::{Arc, Weak};
use std::time::Instant;

use parking_lot::Mutex;
use protocol::client::agent_catalog::{self, AgentCatalogClient, Catalog};
use protocol::client::projects::{Change, ProjectList, ProjectsClient};
use protocol::client::providers::{Configurations, ProvidersClient};
use protocol::client::updates::{HubUpdatesClient, UpdateStatus};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::Rev;
use rrpc::{Apply, Error, Message, Read, Result};
use rrpc_views::{Published, View, ViewExt as _};

use super::projects::Scope;
use super::{ProjectLink, Scheduled};
use crate::Connection;

pub type ProjectWatch = ListWatch<ProjectList>;

/// Each reader has its own signal. The last reader to leave stops the subscription.
#[derive(Clone)]
pub struct ListWatch<S> {
    view: View<S>,
    subscription: Arc<Subscription<S>>,
}

struct Subscription<S> {
    view: View<S>,
    active: Mutex<Option<Active>>,
}

struct Active {
    scope: Arc<Scope>,
    task: Option<Scheduled>,
}

/// Held by a hub across connections, or by a single connection for its own readers.
pub(crate) struct Views<S>(Weak<Subscription<S>>);

impl<S> Default for Views<S> {
    fn default() -> Self {
        Self(Weak::new())
    }
}

impl<S: List> Views<S> {
    pub(crate) fn watch(&mut self, connection: Option<&Connection>) -> ListWatch<S> {
        let subscription = self.0.upgrade().unwrap_or_else(|| {
            let subscription = Arc::new(Subscription { view: View::new(), active: Mutex::default() });
            self.0 = Arc::downgrade(&subscription);
            if let Some(connection) = connection {
                subscription.connect(connection);
            }
            subscription
        });
        ListWatch { view: subscription.view.clone(), subscription }
    }

    pub(crate) fn reconnect(&self, connection: Option<&Connection>) {
        if let Some(subscription) = self.0.upgrade() {
            match connection {
                Some(connection) => subscription.connect(connection),
                None => subscription.invalidate(Error::Unauthorized),
            }
        }
    }
}

impl<S> ListWatch<S> {
    /// A view can display the last complete list during a same-device reconnect.
    pub fn current(&self) -> Result<Option<Published<S>>> {
        self.view.current()
    }

    pub fn changed(&self) -> &flume::Receiver<()> {
        self.view.changed()
    }

    /// Wait for local application only. A timeout here leaves the committed rename intact.
    pub fn wait_through(&self, revision: Rev, deadline: Instant) -> Result<Arc<S>> {
        self.view.wait_through(revision.get(), deadline)
    }
}

impl ListWatch<Configurations> {
    // Goes at client protocol 7. Check before ClientError groups a changed protocol with an unsupported read.
    pub fn configurations(&self, records: &crate::records::Snapshot) -> Result<Option<Published<Configurations>>> {
        match self.current() {
            Err(Error::Unsupported) => {
                let value = Arc::new(records.provider_configurations());
                // Client 6 has no list revision. Zero cannot satisfy a committed edit's visibility requirement.
                Ok(Some(Published { through: 0, value, fresh: true }))
            }
            result => result,
        }
    }
}

impl crate::Hub {
    // Goes at client protocol 7. Only 6 reads discovery from the records feed.
    pub fn watch_models(&self, retry: bool) -> crate::Result<Option<ListWatch<Catalog>>> {
        let connection = self.ready()?;
        let Some(watch) = connection.watch_models() else { return Ok(None) };
        if retry && !matches!(watch.current(), Ok(None | Some(Published { fresh: true, .. }))) {
            watch.subscription.connect(&connection);
        }
        Ok(Some(watch))
    }
}

impl Connection {
    pub(super) fn list_snapshot<S: List>(&self, minimum: Option<Rev>) -> Result<S> {
        self.snapshot(|client| {
            let mut read = S::read(client);
            if let Some(through) = minimum {
                read = read.at_least(through.get());
            }
            read.snapshot()
        })
    }

    /// Run a finite read on the link's executor. The caller and the exchange share one deadline.
    pub(super) fn snapshot<S, F>(&self, start: impl FnOnce(rrpc::Client) -> F) -> Result<S>
    where
        S: Send + 'static,
        F: Future<Output = Result<S>> + Send + 'static,
    {
        let until = Instant::now() + INITIAL_READ;
        let link = self.project_link()?;
        let read = start(link.client(until));
        let (send, recv) = flume::bounded(1);
        let _running = link.schedule(Box::pin(async move {
            let _ = send.try_send(read.await);
        }))?;
        recv.recv_deadline(until).map_err(|error| match error {
            flume::RecvTimeoutError::Timeout => Error::Timeout,
            flume::RecvTimeoutError::Disconnected => Error::Disconnected,
        })?
    }

    pub fn watch_projects(&self) -> ProjectWatch {
        match self.inner.projects.get() {
            Some(link) => link.watches.direct.lock().watch(Some(self)),
            None => Views::default().watch(Some(self)),
        }
    }

    /// A demand revision only identifies a list on this connection. Rebind after reconnect.
    pub fn watch_models(&self) -> Option<ListWatch<Catalog>> {
        self.application_client()?;
        let link = self.inner.projects.get()?;
        Some(link.watches.models.lock().watch(Some(self)))
    }
}

pub(crate) trait List: Message + Sync + Apply<Self::Change> {
    type Change: Message;
    fn read(client: rrpc::Client) -> Read<Self, Self::Change>;
}

impl List for Catalog {
    type Change = agent_catalog::Change;

    fn read(client: rrpc::Client) -> Read<Self, Self::Change> {
        AgentCatalogClient::new(client).current()
    }
}

impl List for ProjectList {
    type Change = Change;

    fn read(client: rrpc::Client) -> Read<Self, Change> {
        ProjectsClient::new(client).summaries()
    }
}

impl List for Configurations {
    type Change = Self;

    fn read(client: rrpc::Client) -> Read<Self, Self> {
        ProvidersClient::new(client).configurations()
    }
}

impl List for UpdateStatus {
    type Change = Self;

    fn read(client: rrpc::Client) -> Read<Self, Self> {
        HubUpdatesClient::new(client).current()
    }
}

impl<S: List> Subscription<S> {
    fn connect(self: &Arc<Self>, connection: &Connection) {
        let Some(link) = connection.inner.projects.get() else {
            // Goes at client protocol 7. A hub on 6 can omit Projects from Hello.
            return self.invalidate(Error::Unsupported);
        };
        let mut attached = link.watches.attached.lock();
        // The connection can close between a successful hello and the handoff to the hub's readers.
        if attached.revoked {
            return self.invalidate(Error::Unauthorized);
        }
        let mut active = self.active.lock();
        if active.as_ref().is_some_and(|previous| previous.scope != link.scope) {
            self.view.invalidate(Error::Unauthorized);
        }
        let owner = Arc::downgrade(self);
        let owner: Weak<dyn Reader> = owner;
        attached.readers.retain(|other| other.strong_count() != 0 && !other.ptr_eq(&owner));
        attached.readers.push(owner);
        if connection.is_disconnected() {
            self.view.disconnect();
            *active = Some(Active { scope: link.scope.clone(), task: None });
            return;
        }
        let read = S::read(link.client(Instant::now() + INITIAL_READ));
        let driver = self.view.connect(read.view());
        *active = None;
        match link.schedule(Box::pin(driver)) {
            Ok(task) => *active = Some(Active { scope: link.scope.clone(), task: Some(task) }),
            Err(error) => self.view.invalidate(error),
        }
    }

    fn invalidate(&self, error: Error) {
        let mut active = self.active.lock();
        self.view.invalidate(error);
        *active = None;
    }
}

#[derive(Default)]
pub(super) struct Watches {
    direct: Mutex<Views<ProjectList>>,
    models: Mutex<Views<Catalog>>,
    attached: Mutex<Attached>,
}

#[derive(Default)]
struct Attached {
    revoked: bool,
    readers: Vec<Weak<dyn Reader>>,
}

impl ProjectLink {
    pub(in crate::client) fn ended(&self, revoked: bool) {
        let mut attached = self.watches.attached.lock();
        if attached.revoked {
            return;
        }
        attached.revoked = revoked;
        for subscription in attached.readers.iter().filter_map(Weak::upgrade) {
            subscription.ended(&self.scope, revoked);
        }
    }
}

trait Reader: Send + Sync {
    fn ended(&self, scope: &Arc<Scope>, revoked: bool);
}

impl<S: Send + Sync> Reader for Subscription<S> {
    fn ended(&self, scope: &Arc<Scope>, revoked: bool) {
        let mut active = self.active.lock();
        // A delayed close belongs to one connection, even if its replacement proved the same keys.
        if let Some(current) = active.as_mut()
            && Arc::ptr_eq(&current.scope, scope)
        {
            if revoked {
                self.view.invalidate(Error::Unauthorized);
                *active = None;
            } else {
                self.view.disconnect();
                current.task = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_unsupported_provider_read_uses_records() {
        let records = crate::records::Snapshot::default();
        let mut lists = Views::<Configurations>::default();
        let reader = lists.watch(None);
        assert_eq!(reader.configurations(&records), Ok(None));
        for error in [Error::Timeout, Error::Unavailable, Error::Incompatible, Error::Unauthorized] {
            reader.view.invalidate(error);
            assert_eq!(reader.configurations(&records), Err(error));
        }

        reader.view.invalidate(Error::Unsupported);
        let list = reader.configurations(&records).unwrap().unwrap();
        assert!(list.fresh);
        assert_eq!(list.through, 0);
        assert_eq!(*list.value, records.provider_configurations());
    }
}
