use std::sync::{Arc, Weak};
use std::time::Instant;

use parking_lot::Mutex;
use protocol::client::account_limits::Heard;
use protocol::client::providers::Configurations;
use protocol::client::v7::ClientToHub;
use protocol::model::Rev;
use rrpc::{Apply, Error, Message, Read, Result};
use rrpc_runtime::Session;
use rrpc_views::{Published, Shared, Subscriptions};

use super::application::{Application, Scope};
use crate::Connection;
use crate::diagnostics::Recorder;

#[derive(Clone)]
pub struct ListWatch<S>(Shared<S>);

pub(crate) struct Lists {
    session: Session,
    scope: Option<Arc<Scope>>,
    pub(crate) subscriptions: Subscriptions,
    recorder: Arc<Recorder>,
}

fn session(recorder: Arc<Recorder>) -> Session {
    Session::observed(ClientToHub::spec(), move |name, pending| {
        let Some(attempt) = recorder.sent(name) else { return pending };
        pending.map(move |answer| {
            attempt.answered(&answer);
            answer
        })
    })
}

impl Lists {
    pub(crate) fn new(recorder: Arc<Recorder>) -> Self {
        let session = session(recorder.clone());
        Self { subscriptions: Subscriptions::new(session.client()), session, scope: None, recorder }
    }

    pub(crate) fn disconnected(&self) {
        self.session.disconnected();
        self.subscriptions.disconnected();
    }

    pub(crate) fn forget(&mut self, reason: Error) {
        std::mem::replace(&mut self.session, session(self.recorder.clone())).end(reason);
        self.scope = None;
        self.subscriptions.replace(self.session.client(), reason);
    }

    pub(crate) fn connected(owner: &Arc<Mutex<Self>>, connection: &Connection) {
        let Some(app) = connection.inner.application.get() else {
            let mut lists = owner.lock();
            lists.forget(Error::Unsupported);
            lists.session.unsupported();
            lists.subscriptions.start(|_| Err(Error::Unsupported));
            return;
        };
        let mut watches = app.watches.0.lock();
        let mut lists = owner.lock();
        if watches.revoked {
            return lists.forget(Error::Unauthorized);
        }
        if lists.scope.as_ref().is_some_and(|previous| *previous != app.scope) {
            lists.forget(Error::Unauthorized);
        }
        #[cfg(any(test, feature = "testing"))]
        if app.rpc.channel.is_adapter() {
            lists.subscriptions.disconnect_adapter();
        }
        lists.scope = Some(app.scope.clone());
        watches.owners.retain(|previous| previous.strong_count() != 0);
        watches.owners.push(Arc::downgrade(owner));
        if connection.is_disconnected() {
            lists.disconnected();
        } else if let Err(error) = lists.session.authenticated(&app.rpc.channel) {
            lists.forget(error);
        } else {
            let inner = Arc::downgrade(&connection.inner);
            lists.subscriptions.start(move |work| {
                let inner = inner.upgrade().ok_or(Error::Disconnected)?;
                inner.application.get().ok_or(Error::Unsupported)?.schedule(work)
            });
        }
    }
}

#[derive(Default)]
pub(super) struct Watches(Mutex<Attached>);

#[derive(Default)]
struct Attached {
    revoked: bool,
    owners: Vec<Weak<Mutex<Lists>>>,
}

impl Application {
    pub(in crate::client) fn ended(&self, revoked: bool) {
        self.rpc.channel.end(if revoked { Error::Unauthorized } else { Error::Disconnected });
        let mut watches = self.watches.0.lock();
        watches.revoked |= revoked;
        for owner in watches.owners.iter().filter_map(Weak::upgrade) {
            let mut lists = owner.lock();
            // A delayed close belongs to one dial, even if the replacement proved the same keys.
            if lists.scope.as_ref().is_some_and(|scope| Arc::ptr_eq(scope, &self.scope)) {
                if revoked {
                    lists.forget(Error::Unauthorized);
                } else {
                    lists.disconnected();
                    #[cfg(any(test, feature = "testing"))]
                    if self.rpc.channel.is_adapter() {
                        lists.subscriptions.disconnect_adapter();
                    }
                }
            }
        }
    }
}

impl<S: Message + Sync> ListWatch<S> {
    /// Follow this session's shared view, including when first opened offline.
    pub fn new<U: Message>(read: Read<S, U>) -> Self
    where
        S: Apply<U>,
    {
        Self(Shared::new(read))
    }

    pub fn accepts<U: Message>(&self, read: &Read<S, U>) -> bool {
        self.0.accepts(read)
    }

    /// Restart a failed driver for every reader.
    pub fn retry(&self) {
        self.0.retry();
    }
}

impl<S> ListWatch<S> {
    /// A view can display the last complete list during a same-device reconnect.
    pub fn current(&self) -> Result<Option<Published<S>>> {
        self.0.view().current()
    }

    /// Nothing while reconnecting, when the hub may have changed it since.
    pub fn fresh(&self) -> Result<Option<Arc<S>>> {
        self.0.view().fresh()
    }

    pub fn changed(&self) -> &flume::Receiver<()> {
        self.0.view().changed()
    }

    /// Wait for the subscription to apply a list through this revision.
    pub fn wait_through(&self, revision: Rev, deadline: Instant) -> Result<Arc<S>> {
        self.0.view().wait_through(revision.get(), deadline)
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

#[cfg(test)]
mod tests {
    use protocol::client::projects::ProjectsClient;
    use protocol::client::providers::ProvidersClient;
    use protocol::client::workspaces::WorkspacesClient;

    use super::*;

    #[test]
    fn a_known_chat_and_each_list_share_only_their_own_scope_even_before_dialing() {
        let hub = crate::Hub::of(Arc::new(crate::hub::Kept::new()));
        let chat = hub.open_chat(&"s".into());
        let list = hub.chat_list(&"w".into());
        let workspaces: WorkspacesClient = hub.client();
        let index = ListWatch::new(workspaces.list());

        chat.0.view().invalidate(Error::Expired);
        assert_eq!(hub.open_chat(&"s".into()).current(), Err(Error::Expired));
        assert_eq!(hub.open_chat(&"other".into()).current(), Ok(None));
        assert_eq!(list.current(), Ok(None));

        list.0.view().invalidate(Error::Unavailable);
        assert_eq!(hub.chat_list(&"w".into()).current(), Err(Error::Unavailable));
        assert_eq!(hub.chat_list(&"other".into()).current(), Ok(None));
        assert_eq!(index.current(), Ok(None));

        index.0.view().invalidate(Error::Unauthorized);
        assert_eq!(ListWatch::new(workspaces.list()).current(), Err(Error::Unauthorized));
    }

    #[test]
    fn only_the_same_call_with_the_same_arguments_is_shared() {
        let lists = Lists::new(Arc::default());
        let client: ProjectsClient = lists.subscriptions.client();
        let read = || client.progress("first".into());
        let first = ListWatch::new(read());
        let same = ListWatch::new(read());
        let other = ListWatch::new(client.progress("second".into()));
        assert!(first.accepts(&read()));
        assert!(!other.accepts(&read()));
        for different in [read().at_least(1), read().until(Instant::now())] {
            assert!(!first.accepts(&different));
        }

        first.0.view().invalidate(Error::Unavailable);
        assert_eq!(same.current(), Err(Error::Unavailable));
        assert_eq!(other.current(), Ok(None));
        assert_eq!(ListWatch::new(read().at_least(1)).current(), Ok(None));

        drop(lists);
        assert_eq!(ListWatch::new(read()).current(), Err(Error::Disconnected));
    }

    #[test]
    fn only_an_unsupported_provider_read_uses_records() {
        let records = crate::records::Snapshot::default();
        let lists = Lists::new(Arc::default());
        let reader = ListWatch::new(lists.subscriptions.client::<ProvidersClient>().configurations());
        assert_eq!(reader.configurations(&records), Ok(None));
        for error in [Error::Timeout, Error::Unavailable, Error::Incompatible, Error::Unauthorized] {
            reader.0.view().invalidate(error);
            assert_eq!(reader.configurations(&records), Err(error));
        }

        reader.0.view().invalidate(Error::Unsupported);
        let list = reader.configurations(&records).unwrap().unwrap();
        assert!(list.fresh);
        assert_eq!(list.through, 0);
        assert_eq!(*list.value, records.provider_configurations());
    }
}
