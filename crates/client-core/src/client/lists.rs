use std::any::Any;
use std::sync::{Arc, Weak};
use std::time::Instant;

use parking_lot::Mutex;
use protocol::client::account_limits::Heard;
use protocol::client::providers::Configurations;
use protocol::client::v7::ClientToHub;
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::Rev;
use rrpc::{Apply, Client, Error, Message, Read, Result};
use rrpc_views::{Published, View, ViewExt as _};

use super::application::{Application, Scope};
use super::{Scheduled, Work};
use crate::Connection;

/// Each reader has its own signal. The last reader to leave stops the subscription.
#[derive(Clone)]
pub struct ListWatch<S> {
    view: View<S>,
    subscription: Arc<Subscription<S>>,
}

struct Subscription<S> {
    asked: Result<Asked>,
    follow: Follow<S>,
    view: View<S>,
    active: Mutex<Option<Active>>,
}

/// Makes the call on a connection's client, and puts what it's sent in the view.
type Follow<S> = Box<dyn Fn(&View<S>, Client) -> Work + Send + Sync>;

/// The method and its encoded arguments.
type Asked = (&'static str, Vec<u8>);

struct Active {
    scope: Arc<Scope>,
    task: Option<Scheduled>,
}

/// What's followed on one hub, over every connection. The hub reads a list again for each subscription to it, so
/// readers making the same call share one.
#[derive(Default)]
pub(crate) struct Lists(Vec<Weak<dyn Reader>>);

impl Lists {
    pub(crate) fn watch<C, S, U>(
        &mut self,
        call: impl Fn(C) -> Read<S, U> + Send + Sync + 'static,
        connection: Option<&Connection>,
    ) -> ListWatch<S>
    where
        C: From<Client>,
        S: Message + Sync + Apply<U>,
        U: Message,
    {
        self.0.retain(|list| list.strong_count() != 0);
        let asked = call(C::from(ClientToHub::client(Unsent))).request().map(|r| (r.method.name, r.input.clone()));
        let same = |list: Arc<dyn Reader>| {
            let list: Arc<dyn Any + Send + Sync> = (*list.asked() == asked).then_some(list)?;
            list.downcast::<Subscription<S>>().ok()
        };
        let shared = self.0.iter().filter_map(Weak::upgrade).find_map(same);
        let subscription = shared.unwrap_or_else(|| {
            let follow = move |view: &View<S>, client| -> Work { Box::pin(view.connect(call(C::from(client)).view())) };
            let subscription =
                Arc::new(Subscription { asked, follow: Box::new(follow), view: View::new(), active: Mutex::default() });
            let list = Arc::downgrade(&subscription);
            self.0.push(list);
            if let Some(connection) = connection {
                subscription.connect(connection);
            }
            subscription
        });
        ListWatch { view: subscription.view.clone(), subscription }
    }

    pub(crate) fn reconnect(&self, connection: Option<&Connection>) {
        for list in self.0.iter().filter_map(Weak::upgrade) {
            list.reconnect(connection);
        }
    }
}

/// Says what a call asks for without sending it, since a list can be followed before there's a connection.
struct Unsent;

impl rrpc::Link for Unsent {
    fn enqueue(&self, _: rrpc::Request) -> Result<rrpc::Pending<Vec<u8>>> {
        Err(Error::Disconnected)
    }

    fn exchange(&self, _: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
        Box::pin(std::future::ready(Err(Error::Disconnected)))
    }
}

impl<S: Send + Sync + 'static> ListWatch<S> {
    pub(crate) fn retry(&self, connection: &Connection) {
        if !matches!(self.current(), Ok(None | Some(Published { fresh: true, .. }))) {
            self.subscription.connect(connection);
        }
    }
}

impl<S> ListWatch<S> {
    /// A view can display the last complete list during a same-device reconnect.
    pub fn current(&self) -> Result<Option<Published<S>>> {
        self.view.current()
    }

    /// Nothing while reconnecting, when the hub may have changed it since.
    pub fn fresh(&self) -> Result<Option<Arc<S>>> {
        Ok(self.current()?.filter(|list| list.fresh).map(|list| list.value))
    }

    pub fn changed(&self) -> &flume::Receiver<()> {
        self.view.changed()
    }

    /// Wait for the subscription to apply a list through this revision.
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

impl ListWatch<Heard> {
    /// The last the hub said, which still stands while reconnecting. Nothing of any account before it has said, and
    /// from a hub that doesn't serve the list.
    pub fn heard(&self) -> Arc<Heard> {
        self.current().ok().flatten().map_or_default(|read| read.value)
    }
}

impl<S: Send + Sync + 'static> Subscription<S> {
    fn connect(self: &Arc<Self>, connection: &Connection) {
        let Some(application) = connection.inner.application.get() else {
            // Goes at client protocol 7. A connection on 6 has no rRPC lists.
            return self.invalidate(Error::Unsupported);
        };
        let mut attached = application.watches.attached.lock();
        // The connection can close between a successful hello and the handoff to the hub's readers.
        if attached.revoked {
            return self.invalidate(Error::Unauthorized);
        }
        let mut active = self.active.lock();
        if active.as_ref().is_some_and(|previous| previous.scope != application.scope) {
            self.view.invalidate(Error::Unauthorized);
        }
        let owner = Arc::downgrade(self);
        let owner: Weak<dyn Reader> = owner;
        attached.readers.retain(|other| other.strong_count() != 0 && !other.ptr_eq(&owner));
        attached.readers.push(owner);
        if connection.is_disconnected() {
            self.view.disconnect();
            *active = Some(Active { scope: application.scope.clone(), task: None });
            return;
        }
        let driver = (self.follow)(&self.view, application.client(Instant::now() + INITIAL_READ));
        *active = None;
        match application.schedule(driver) {
            Ok(task) => *active = Some(Active { scope: application.scope.clone(), task: Some(task) }),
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
    attached: Mutex<Attached>,
}

#[derive(Default)]
struct Attached {
    revoked: bool,
    readers: Vec<Weak<dyn Reader>>,
}

impl Application {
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

trait Reader: Any + Send + Sync {
    fn asked(&self) -> &Result<Asked>;
    fn reconnect(self: Arc<Self>, connection: Option<&Connection>);
    fn ended(&self, scope: &Arc<Scope>, revoked: bool);
}

impl<S: Send + Sync + 'static> Reader for Subscription<S> {
    fn asked(&self) -> &Result<Asked> {
        &self.asked
    }

    fn reconnect(self: Arc<Self>, connection: Option<&Connection>) {
        match connection {
            Some(connection) => self.connect(connection),
            None => self.invalidate(Error::Unauthorized),
        }
    }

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
    use protocol::client::providers::ProvidersClient;

    use super::*;

    #[test]
    fn only_the_same_call_with_the_same_arguments_is_shared() {
        let mut lists = Lists::default();
        let mut limits = |argument: u8| {
            let call = move |client: Client| {
                Read::<Heard, Heard>::new(client.clone(), client.request("AccountLimits.heard", vec![argument], None))
            };
            lists.watch(call, None)
        };
        let (first, same, other) = (limits(1), limits(1), limits(2));

        assert!(Arc::ptr_eq(&first.subscription, &same.subscription));
        assert!(!Arc::ptr_eq(&first.subscription, &other.subscription));
    }

    #[test]
    fn only_an_unsupported_provider_read_uses_records() {
        let records = crate::records::Snapshot::default();
        let reader = Lists::default().watch(|api: ProvidersClient| api.configurations(), None);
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
