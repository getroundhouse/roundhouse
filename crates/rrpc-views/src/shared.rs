use std::any::Any;
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use rrpc::{Apply, Client, Error, Message, Read, Request, Result};

use crate::{View, ViewExt as _};

pub type Work = std::pin::Pin<Box<dyn Future<Output = ()> + Send>>;
pub type Scheduled = Box<dyn Send + Sync>;
type Schedule = dyn Fn(Work) -> Result<Scheduled> + Send + Sync;

/// The host owns the readers' session. Neither a client nor an open view keeps the host alive.
pub struct Subscriptions(Arc<Mutex<State>>);

struct State {
    client: Client,
    schedule: Option<Box<Schedule>>,
    readers: Vec<Weak<dyn Reader>>,
}

pub struct Shared<S> {
    view: View<S>,
    owner: Option<Arc<Subscription<S>>>,
}

struct Subscription<S> {
    request: Request,
    session: Weak<Mutex<State>>,
    view: View<S>,
    follow: fn(&View<S>, Client, Request) -> Work,
    driver: Mutex<Option<Scheduled>>,
}

trait Reader: Any + Send + Sync {
    fn request(&self) -> &Request;
    fn start(&self, state: &State);
    fn reset(&self, error: Option<Error>);
}

impl Subscriptions {
    pub fn new(client: Client) -> Self {
        Self(Arc::new(Mutex::new(State { client, schedule: None, readers: vec![] })))
    }

    pub fn client<C: From<Client>>(&self) -> C {
        let client = self.0.lock().client.clone();
        let views = Arc::downgrade(&self.0);
        C::from(client.with_views(views))
    }

    /// Existing session watches recover on their own. Start pending and previously failed reads.
    pub fn start(&self, schedule: impl Fn(Work) -> Result<Scheduled> + Send + Sync + 'static) {
        let mut state = self.0.lock();
        state.schedule = Some(Box::new(schedule));
        for reader in state.readers.iter().filter_map(Weak::upgrade) {
            reader.start(&state);
        }
    }

    /// A change of authority clears every value before an existing reader can follow the new session.
    pub fn replace(&self, client: Client, error: Error) {
        let mut state = self.0.lock();
        state.client = client;
        state.reset(Some(error));
    }

    /// In-memory adapters have no transport loop to restart a watch on redial.
    #[cfg(any(test, feature = "testing"))]
    pub fn disconnect_adapter(&self) {
        self.0.lock().reset(None);
    }

    pub fn disconnected(&self) {
        self.0.lock().schedule = None;
    }
}

impl State {
    fn reset(&mut self, error: Option<Error>) {
        self.schedule = None;
        for reader in self.readers.iter().filter_map(Weak::upgrade) {
            reader.reset(error);
        }
    }
}

impl<S: Message + Sync> Shared<S> {
    /// Start when connected. Identical reads on this session share a driver until the last observer leaves.
    pub fn new<U: Message>(read: Read<S, U>) -> Self
    where
        S: Apply<U>,
    {
        match Self::subscribe(read) {
            Ok(owner) => Self { view: owner.view.clone(), owner: Some(owner) },
            Err(error) => Self { view: View::initial(Some(error)), owner: None },
        }
    }

    fn subscribe<U: Message>(read: Read<S, U>) -> Result<Arc<Subscription<S>>>
    where
        S: Apply<U>,
    {
        let session = read.views::<Mutex<State>>()?;
        let mut state = session.lock();
        let request = read.into_request(&state.client)?;
        state.readers.retain(|list| list.strong_count() != 0);
        let same = |list: Arc<dyn Reader>| {
            let list: Arc<dyn Any + Send + Sync> = list.request().same_read(&request).then_some(list)?;
            list.downcast::<Subscription<S>>().ok()
        };
        let owner = state.readers.iter().filter_map(Weak::upgrade).find_map(same).unwrap_or_else(|| {
            let owner = Arc::new(Subscription {
                request,
                session: Arc::downgrade(&session),
                view: View::new(),
                follow: |view, client, request| Box::pin(view.connect(Read::<S, U>::new(client, Ok(request)).view())),
                driver: Mutex::default(),
            });
            state.readers.push(Arc::downgrade(&owner) as Weak<dyn Reader>);
            owner
        });
        owner.start(&state);
        Ok(owner)
    }

    pub fn retry(&self) {
        if let Some(owner) = &self.owner
            && let Some(session) = owner.session.upgrade()
        {
            owner.start(&session.lock());
        }
    }

    pub fn accepts<U: Message>(&self, read: &Read<S, U>) -> bool {
        let Some(owner) = &self.owner else { return false };
        let Some(session) = owner.session.upgrade() else { return false };
        read.matches(&session.lock().client, &owner.request)
    }
}

impl<S: Send + Sync + 'static> Reader for Subscription<S> {
    fn request(&self) -> &Request {
        &self.request
    }

    fn start(&self, state: &State) {
        let Some(schedule) = &state.schedule else { return };
        let mut driver = self.driver.lock();
        if self.view.following() {
            return;
        }
        match schedule((self.follow)(&self.view, state.client.clone(), self.request.clone())) {
            Ok(task) => *driver = Some(task),
            Err(error) => self.view.invalidate(error),
        }
    }

    fn reset(&self, error: Option<Error>) {
        let mut driver = self.driver.lock();
        match error {
            Some(error) => self.view.invalidate(error),
            None => self.view.disconnect(),
        }
        *driver = None;
    }
}

impl<S> Shared<S> {
    pub fn view(&self) -> &View<S> {
        &self.view
    }
}

impl<S> Clone for Shared<S> {
    fn clone(&self) -> Self {
        Self { view: self.view.clone(), owner: self.owner.clone() }
    }
}
