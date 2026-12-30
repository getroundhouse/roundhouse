use std::cell::RefCell;
use std::sync::{Arc, Weak};
use std::task::{Context, Waker};
use std::time::Instant;

use protocol::client::account_limits::AccountLimitsClient;
use protocol::client::agent_catalog::AgentCatalogClient;
use protocol::client::projects::{ProjectList, ProjectsClient, Summary};
use protocol::client::v7::ClientToHub;
use protocol::model::Rev;
use rrpc::{Delivery, Error, Generation, Incoming, Opening, Result, Task};

use crate::client::{Scheduled, Work};
use crate::stand_in_hub::{self, Does, StandIn};
use crate::{Connection, Hub};

// Keep the old task pollable even after cancellation, as if the executor had already started its last poll.
thread_local! {
    static STARTED: RefCell<Option<Driver>> = const { RefCell::new(None) };
}

struct Driver {
    work: Work,
    running: Weak<()>,
}

impl Driver {
    fn take() -> Self {
        STARTED.take().unwrap()
    }

    fn poll(&mut self) -> bool {
        self.work.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_ready()
    }
}

fn schedule(work: Work) -> std::io::Result<Scheduled> {
    let running = Arc::new(());
    let previous = STARTED.replace(Some(Driver { work, running: Arc::downgrade(&running) }));
    if previous.is_some() {
        return Err(std::io::Error::other("two drivers"));
    }
    Ok(Box::new(running))
}

pub(super) struct Current;

impl Generation for Current {
    fn current(&self) -> bool {
        true
    }

    fn ended(&self) -> Task<'_, ()> {
        Box::pin(std::future::pending())
    }
}

pub(super) struct Feed(pub(super) flume::Receiver<Result<Delivery>>);

impl Incoming for Feed {
    fn generation(&self) -> Result<Arc<dyn Generation>> {
        Ok(Arc::new(Current))
    }

    fn ready(&self) -> bool {
        true
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(async { self.0.recv_async().await.unwrap_or(Err(Error::Disconnected)) })
    }
}

struct Link {
    initial: ProjectList,
    updates: flume::Receiver<Result<Delivery>>,
    activity: Option<flume::Receiver<Result<Vec<u8>>>>,
}

impl Link {
    fn new(initial: ProjectList, updates: flume::Receiver<Result<Delivery>>) -> Self {
        Self { initial, updates, activity: None }
    }
}

impl rrpc::Link for Link {
    fn enqueue(&self, request: rrpc::Request) -> Result<rrpc::Pending<Vec<u8>>> {
        assert_eq!(request.method.name, "Connection.set_activity");
        let reply = self.activity.clone().unwrap();
        Ok(rrpc::Pending::new(request.deadline.unwrap(), Box::pin(async move { reply.recv_async().await.unwrap() })))
    }

    fn exchange(&self, request: rrpc::Request) -> Task<'_, Opening> {
        assert!(request.watching);
        Box::pin(async move {
            let initial = match request.method.name {
                "Projects.summaries" => rrpc::encode(&self.initial)?,
                "AgentCatalog.current" => rrpc::encode(protocol::client::agent_catalog::Catalog {
                    preferences: None,
                    through: self.initial.through,
                    agents: Vec::new(),
                    entries: Vec::new(),
                    defaults: Vec::new(),
                    availability: None,
                })?,
                // As a hub from before the list answers.
                "AccountLimits.heard" => return Err(Error::Unsupported),
                name => panic!("unexpected subscription {name}"),
            };
            Ok(Opening::Accepted {
                initial,
                through: self.initial.through.get(),
                next: Some(Box::new(Feed(self.updates.clone()))),
            })
        })
    }
}

fn list(name: &str, revision: u64) -> ProjectList {
    let row = Summary { id: "a".into(), name: name.to_owned(), aws: None };
    ProjectList { through: Rev::new(revision), projects: vec![row] }
}

struct Device {
    hub: String,
    caller: String,
}

impl crate::Ends for Device {
    fn end(&self) {}

    fn hub_key(&self) -> Option<String> {
        Some(self.hub.clone())
    }

    fn client_key(&self) -> Option<String> {
        Some(self.caller.clone())
    }

    fn on_this_machine(&self) -> bool {
        false
    }
}

fn connect(hub: &str, caller: &str, initial: ProjectList) -> (Connection, flume::Sender<Result<Delivery>>) {
    let (tx, rx) = flume::bounded(4);
    let device = Device { hub: hub.into(), caller: caller.into() };
    let client = ClientToHub::client(Link::new(initial, rx));
    let (connection, _) = Connection::application_with_scheduler(client, None, device, schedule).unwrap();
    (connection, tx)
}

#[test]
fn a_foreign_read_cannot_join_an_existing_list_or_start_a_driver_on_another_hub() {
    let (a, _a) = connect("a", "device", list("Alpha", 1));
    let (b, _b) = connect("b", "device", list("Beta", 1));
    let hub = Hub::caught_up_on(&a);
    let old: ProjectsClient = hub.client();
    let names = crate::ListWatch::new(hub.client::<ProjectsClient>().summaries());
    let _driver = Driver::take();
    hub.carry_on_to(&b);
    let mut driver = Driver::take();
    assert!(!driver.poll());
    assert_eq!(names.current().unwrap().unwrap().value.projects[0].name, "Beta");
    let rejected = crate::ListWatch::new(old.summaries());
    rejected.retry();
    assert_eq!(rejected.current(), Err(Error::Unauthorized));
    assert!(STARTED.take().is_none());
}

#[test]
fn an_invalid_list_keeps_the_entire_previous_list_and_its_position() {
    let wrong = rrpc::encode(list("Future", 3)).unwrap();
    for malformed in [Delivery::Value(wrong.clone(), 2), Delivery::Replace(wrong, 2)] {
        let (client, tx) = connect("hub", "device", list("Alpha", 1));
        let hub = Hub::caught_up_on(&client);
        let names = crate::ListWatch::new(hub.client::<ProjectsClient>().summaries());
        let mut driver = Driver::take();
        assert!(!driver.poll());

        tx.send(Ok(malformed)).unwrap();
        assert!(driver.poll());

        let stale = names.current().unwrap().unwrap();
        assert!(!stale.fresh);
        assert_eq!(stale.through, 1);
        assert_eq!(*stale.value, list("Alpha", 1));
        assert_eq!(names.wait_through(Rev::new(2), Instant::now()), Err(Error::Malformed));
    }
}

#[test]
fn readers_share_one_watch_from_offline_start_until_the_last_reader_leaves() {
    let hub = Hub::of(Arc::new(crate::hub::Kept::new()));
    let first = crate::ListWatch::new(hub.client::<ProjectsClient>().summaries());
    assert_eq!(first.wait_through(Rev::new(1), Instant::now()), Err(Error::Timeout));
    let (client, _tx) = connect("hub", "device", list("Alpha", 1));
    hub.carry_on_to(&client);
    let mut driver = Driver::take();
    let second = crate::ListWatch::new(hub.client::<ProjectsClient>().summaries());
    assert!(STARTED.take().is_none());

    assert!(!driver.poll());
    let a = first.current().unwrap().unwrap();
    let b = second.current().unwrap().unwrap();
    assert!(Arc::ptr_eq(&a.value, &b.value));
    assert!(first.changed().try_recv().is_ok());
    assert!(second.changed().try_recv().is_ok());
    drop(first);
    assert!(driver.running.upgrade().is_some());
    drop(second);
    assert!(driver.running.upgrade().is_none());
    client.disconnect();
}

#[test]
fn a_reconnect_needs_its_own_list_even_at_the_same_revision_and_ignores_a_late_close() {
    let (old, tx) = connect("hub", "device", list("Old", 5));
    let hub = Hub::caught_up_on(&old);
    let names = crate::ListWatch::new(hub.client::<ProjectsClient>().summaries());
    let mut previous = Driver::take();
    assert!(!previous.poll());
    let wait = || names.wait_through(Rev::new(5), Instant::now());

    old.disconnect();
    let stale = names.current().unwrap().unwrap();
    assert!(!stale.fresh);
    assert_eq!(*stale.value, list("Old", 5));
    assert_eq!(wait(), Err(Error::Timeout));
    let (new, _new_tx) = connect("hub", "device", list("New", 5));
    hub.carry_on_to(&new);
    assert_eq!(wait(), Err(Error::Timeout));
    assert_eq!(names.current().unwrap().unwrap(), stale);
    assert!(previous.running.upgrade().is_none());
    let mut current = Driver::take();
    assert!(!current.poll());
    assert_eq!(*wait().unwrap(), list("New", 5));

    tx.send(Ok(Delivery::Value(rrpc::encode(list("Late", 6)).unwrap(), 6))).unwrap();
    assert!(previous.poll());
    old.application_ended()(Error::Unauthorized);
    assert_eq!(*wait().unwrap(), list("New", 5));
    let (restored, _tx) = connect("hub", "device", list("Restored", 1));
    hub.carry_on_to(&restored);
    let mut recovery = Driver::take();
    assert!(!recovery.poll());
    assert_eq!(wait(), Err(Error::Timeout));
    assert_eq!(*names.current().unwrap().unwrap().value, list("Restored", 1));
    restored.disconnect();
    new.disconnect();
}

#[test]
fn a_hub_without_the_limits_list_has_none_heard_and_its_other_lists_carry_on() {
    let (client, tx) = connect("hub", "device", list("Alpha", 1));
    let hub = Hub::caught_up_on(&client);
    let limits = crate::ListWatch::new(hub.client::<AccountLimitsClient>().heard());
    let mut refused = Driver::take();
    let names = crate::ListWatch::new(hub.client::<ProjectsClient>().summaries());
    let mut driver = Driver::take();

    assert!(refused.poll());
    assert!(!driver.poll());

    assert_eq!(limits.current(), Err(Error::Unsupported));
    assert!(limits.heard().accounts.is_empty());
    tx.send(Ok(Delivery::Value(rrpc::encode(list("Beta", 2)).unwrap(), 2))).unwrap();
    assert!(!driver.poll());
    assert_eq!(*names.wait_through(Rev::new(2), Instant::now()).unwrap(), list("Beta", 2));
    client.disconnect();
}

#[test]
fn a_refused_records_subscription_invalidates_the_names_on_that_connection() {
    use protocol::client::{ClientRequest, ErrorCode};

    // The hub asks for its records as it connects. Hold the refusal until the names have been read.
    let (refuse, held) = flume::bounded(1);
    let (client, _) = StandIn::default()
        .dialed_as("device")
        .connect_pipe("test", move |request| {
            let ClientRequest::Subscribe(_) = &request else { return Does::Nothing };
            let refused = stand_in_hub::refusing_every_start(&request, ErrorCode::Unauthorized, "revoked");
            Does::After(held.clone(), Box::new(Does::Answers(Box::new(refused))))
        })
        .unwrap();
    let (_tx, rx) = flume::bounded(1);
    client.use_client_seven(ClientToHub::client(Link::new(list("Alpha", 1), rx)), schedule).unwrap();
    let hub = Hub::caught_up_on(&client);
    let names = crate::ListWatch::new(hub.client::<ProjectsClient>().summaries());
    let mut driver = Driver::take();
    assert!(!driver.poll());
    assert!(names.current().unwrap().unwrap().fresh);

    refuse.send(()).unwrap();
    waiting::thread::wait("the refusal to reach the names", || names.current() == Err(Error::Unauthorized));
    client.disconnect();
}

#[test]
fn only_the_same_authenticated_scope_can_keep_names_while_waiting_for_a_replacement() {
    let (client, _tx) = connect("hub", "device", list("Alpha", 5));
    let hub = Hub::caught_up_on(&client);
    let names = crate::ListWatch::new(hub.client::<ProjectsClient>().summaries());
    let mut first = Driver::take();
    assert!(!first.poll());
    for (id, caller, name) in [("other", "device", "Beta"), ("other", "new", "Gamma")] {
        let (replacement, _tx) = connect(id, caller, list(name, 1));
        hub.carry_on_to(&replacement);
        assert!(names.current().unwrap().is_none());
        let mut next = Driver::take();
        assert!(!next.poll());
        assert_eq!(*names.wait_through(Rev::new(1), Instant::now()).unwrap(), list(name, 1));
        replacement.disconnect();
    }
    let (revoked, _tx) = connect("other", "new", list("Lost", 2));
    revoked.application_ended()(Error::Unauthorized);
    hub.carry_on_to(&revoked);
    assert_eq!(names.current(), Err(Error::Unauthorized));
    assert!(STARTED.take().is_none());
    revoked.disconnect();
    let (legacy, _) = stand_in_hub::pipe(|_| Does::Nothing);
    hub.carry_on_to(&legacy);
    assert_eq!(names.current(), Err(Error::Unsupported));
    assert_eq!(names.wait_through(Rev::new(1), Instant::now()), Err(Error::Unsupported));
    legacy.disconnect();
    client.disconnect();
}

#[test]
fn a_revoked_activity_reply_clears_names_only_when_it_belongs_to_the_current_connection() {
    let (updates, stream) = flume::bounded(1);
    let connect = |name| {
        let (reply, replies) = flume::bounded(1);
        let link = Link { initial: list(name, 1), updates: stream.clone(), activity: Some(replies) };
        let (connection, _) =
            Connection::application_with_scheduler(ClientToHub::client(link), None, stand_in_hub::Device, schedule)
                .unwrap();
        (connection, reply)
    };
    let (first, first_reply) = connect("Old");
    let hub = Hub::caught_up_on(&first);
    let names = crate::ListWatch::new(hub.client::<ProjectsClient>().summaries());
    let mut previous = Driver::take();
    assert!(!previous.poll());
    assert!(names.current().unwrap().unwrap().fresh);
    hub.set_in_use(false);

    let (second, second_reply) = connect("New");
    hub.carry_on_to(&second);
    let mut replacement = Driver::take();
    assert!(!replacement.poll());
    first_reply.send(Err(Error::Unauthorized)).unwrap();
    waiting::thread::wait("the revoked connection stayed open", || first.is_disconnected());
    let new = names.current().unwrap().unwrap();
    assert!(new.fresh);
    assert_eq!(*new.value, list("New", 1));
    assert!(!second.is_disconnected());

    second_reply.send(Err(Error::Unauthorized)).unwrap();
    waiting::thread::wait("the revoked replacement stayed open", || second.is_disconnected());
    assert_eq!(names.current(), Err(Error::Unauthorized));
    drop(updates);
}

#[test]
fn model_readers_wake_on_denial_and_retry_and_release_their_shared_driver() {
    let (updates, stream) = flume::bounded(1);
    let link = Link::new(list("Alpha", 1), stream);
    let (connection, _) =
        Connection::application_with_scheduler(ClientToHub::client(link), None, stand_in_hub::Device, schedule)
            .unwrap();
    let hub = Hub::caught_up_on(&connection);
    let first = crate::ListWatch::new(hub.client::<AgentCatalogClient>().current());
    let second = crate::ListWatch::new(hub.client::<AgentCatalogClient>().current());
    let mut driver = Driver::take();
    assert!(!driver.poll());
    for watch in [&first, &second] {
        assert!(watch.changed().try_recv().is_ok());
        assert!(watch.current().unwrap().unwrap().fresh);
    }
    updates.send(Err(Error::Unauthorized)).unwrap();
    assert!(driver.poll());
    for watch in [&first, &second] {
        assert!(watch.changed().try_recv().is_ok());
        assert_eq!(watch.wait_through(Rev::new(1), Instant::now()), Err(Error::Unauthorized));
    }
    first.retry();
    assert!(driver.running.upgrade().is_none());
    let mut fresh = Driver::take();
    assert!(!fresh.poll());
    drop(first);
    assert!(second.changed().try_recv().is_ok());
    assert!(second.current().unwrap().unwrap().fresh);
    assert!(fresh.running.upgrade().is_some());
    drop(second);
    assert!(fresh.running.upgrade().is_none());
}
