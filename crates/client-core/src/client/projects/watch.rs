use std::sync::{Arc, Weak};
use std::time::Instant;

use parking_lot::Mutex;
use protocol::client::projects::ProjectList;
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::Rev;
use rrpc::{Error, Result};
use rrpc_views::{Published, View, ViewExt as _};

use super::calls::Scope;
use super::{ProjectLink, Scheduled};
use crate::Connection;

/// Each reader has its own signal. The last reader to leave stops the subscription.
#[derive(Clone)]
pub struct ProjectWatch {
    view: View<ProjectList>,
    _subscription: Arc<Subscription>,
}

struct Subscription {
    view: View<ProjectList>,
    active: Mutex<Option<Active>>,
}

struct Active {
    scope: Arc<Scope>,
    task: Option<Scheduled>,
}

/// Held by a hub across connections, or by a single connection for its own readers.
#[derive(Default)]
pub(crate) struct ProjectViews(Weak<Subscription>);

impl ProjectViews {
    pub(crate) fn watch(&mut self, connection: Option<&Connection>) -> ProjectWatch {
        let subscription = self.0.upgrade().unwrap_or_else(|| {
            let subscription = Arc::new(Subscription { view: View::new(), active: Mutex::default() });
            self.0 = Arc::downgrade(&subscription);
            if let Some(connection) = connection {
                subscription.connect(connection);
            }
            subscription
        });
        ProjectWatch { view: subscription.view.clone(), _subscription: subscription }
    }

    pub(crate) fn reconnect(&self, connection: &Connection) {
        if let Some(subscription) = self.0.upgrade() {
            subscription.connect(connection);
        }
    }

    pub(crate) fn forget(&self) {
        if let Some(subscription) = self.0.upgrade() {
            subscription.invalidate(Error::Unauthorized);
        }
    }
}

impl ProjectWatch {
    /// Home can display the last complete list during a same-device reconnect.
    pub fn current(&self) -> Result<Option<Published<ProjectList>>> {
        self.view.current()
    }

    pub fn changed(&self) -> &flume::Receiver<()> {
        self.view.changed()
    }

    /// Wait for local application only. A timeout here leaves the committed rename intact.
    pub fn wait_through(&self, revision: Rev, deadline: Instant) -> Result<Arc<ProjectList>> {
        self.view.wait_through(revision.get(), deadline)
    }
}

impl Connection {
    pub fn watch_projects(&self) -> ProjectWatch {
        match self.inner.projects.get() {
            Some(link) => link.watches.direct.lock().watch(Some(self)),
            None => ProjectViews::default().watch(Some(self)),
        }
    }
}

impl Subscription {
    fn connect(self: &Arc<Self>, connection: &Connection) {
        let Some(link) = connection.inner.projects.get() else {
            // Goes at client protocol 7. Home can use records when a hub on 6 omits Projects from Hello.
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
        attached.readers.retain(|other| other.strong_count() != 0 && !other.ptr_eq(&owner));
        attached.readers.push(owner);
        if connection.is_disconnected() {
            self.view.disconnect();
            *active = Some(Active { scope: link.scope.clone(), task: None });
            return;
        }
        let read = link.client(Instant::now() + INITIAL_READ).summaries().view();
        let driver = self.view.connect(read);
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
    direct: Mutex<ProjectViews>,
    attached: Mutex<Attached>,
}

#[derive(Default)]
struct Attached {
    revoked: bool,
    readers: Vec<Weak<Subscription>>,
}

impl ProjectLink {
    pub(in crate::client) fn ended(&self, revoked: bool) {
        let mut attached = self.watches.attached.lock();
        if attached.revoked {
            return;
        }
        attached.revoked = revoked;
        for subscription in attached.readers.iter().filter_map(Weak::upgrade) {
            let mut active = subscription.active.lock();
            // A delayed close belongs to one connection, even if its replacement proved the same keys.
            if let Some(current) = active.as_mut()
                && Arc::ptr_eq(&current.scope, &self.scope)
            {
                if revoked {
                    subscription.view.invalidate(Error::Unauthorized);
                    *active = None;
                } else {
                    subscription.view.disconnect();
                    current.task = None;
                }
            }
        }
    }
}
