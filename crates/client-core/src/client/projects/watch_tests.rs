use std::cell::RefCell;
use std::sync::{Arc, Weak};
use std::task::{Context, Waker};
use std::time::{Duration, Instant};

use protocol::client::projects::{Change, Edit, ProjectList, Summary};
use protocol::model::Rev;
use rrpc::{Delivery, Error, Generation, Incoming, Opening, Result, Task};

use super::{ProjectLink, Scheduled, Work};
use crate::stand_in_hub::{self, Does};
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

struct Current;

impl Generation for Current {
    fn current(&self) -> bool {
        true
    }

    fn ended(&self) -> Task<'_, ()> {
        Box::pin(std::future::pending())
    }
}

struct Feed(flume::Receiver<Result<Delivery>>);

impl Incoming for Feed {
    fn generation(&self) -> Result<Arc<dyn Generation>> {
        Ok(Arc::new(Current))
    }

    fn ready(&self) -> bool {
        true
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(async { self.0.recv_async().await.unwrap() })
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
    fn identity(&self, _: Option<Vec<u8>>) -> Result<rrpc::OperationId> {
        panic!("a read needs no operation")
    }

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
                    through: self.initial.through,
                    entries: Vec::new(),
                })?,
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

fn row(id: &str, name: &str, revision: u64) -> Summary {
    Summary { id: id.into(), name: name.to_owned(), revision: Rev::new(revision) }
}

fn list(name: &str, revision: u64) -> ProjectList {
    ProjectList { through: Rev::new(revision), projects: vec![row("a", name, revision)] }
}

fn connect(hub: &str, caller: &str, initial: ProjectList) -> (Connection, flume::Sender<Result<Delivery>>) {
    let (client, _) = stand_in_hub::pipe(|_| Does::Nothing);
    let (tx, rx) = flume::bounded(4);
    let link = ProjectLink::new(hub.into(), caller.into(), Link::new(initial, rx), schedule);
    assert!(client.inner.projects.set(link).is_ok());
    (client, tx)
}

fn batch(through: u64, first: Edit, rest: Vec<Edit>) -> Result<Delivery> {
    let change = Change { through: Rev::new(through), first, rest };
    Ok(Delivery::Value(rrpc::encode(change)?, through))
}

#[test]
fn apply_the_whole_batch_then_advance_and_keep_stale_edits_out_after_removal() {
    let (client, tx) = connect("hub", "device", list("Alpha", 1));
    let names = client.watch_projects();
    let mut driver = Driver::take();
    let wait = |n| names.wait_through(Rev::new(n), Instant::now());
    let beta = Edit::Replace(row("c", "Beta", 3));
    tx.send(batch(4, Edit::Replace(row("a", "Zulu", 2)), vec![beta, Edit::Replace(row("b", "Beta", 4))])).unwrap();
    assert!(!driver.poll());
    assert_eq!(wait(4).unwrap().projects, [row("b", "Beta", 4), row("c", "Beta", 3), row("a", "Zulu", 2)]);

    tx.send(batch(5, Edit::Removed("a".into()), vec![])).unwrap();
    tx.send(batch(6, Edit::Replace(row("a", "Alpha", 1)), vec![])).unwrap();
    assert!(!driver.poll());
    assert_eq!(wait(6).unwrap().projects.len(), 2);

    let recovered = list("New", 7);
    tx.send(Ok(Delivery::Replace(rrpc::encode(&recovered).unwrap(), 7))).unwrap();
    tx.send(Ok(Delivery::Progress(8))).unwrap();
    assert!(!driver.poll());
    let applied = wait(8).unwrap();
    assert_eq!(applied.through, Rev::new(8));
    assert_eq!(applied.projects, recovered.projects);

    tx.send(batch(5, Edit::Removed("a".into()), vec![])).unwrap();
    assert!(driver.poll());
    assert_eq!(wait(8), Err(Error::Lagged));
    assert_eq!(names.current().unwrap().unwrap().value, applied);
}

#[test]
fn a_failing_edit_keeps_the_entire_previous_list_and_its_position() {
    let invalid = Edit::Replace(row("b", "Future", 3));
    let wrong = Change { through: Rev::new(3), first: Edit::Removed("a".into()), rest: vec![] };
    for malformed in [
        batch(2, Edit::Removed("a".into()), vec![invalid]).unwrap(),
        Delivery::Value(rrpc::encode(wrong).unwrap(), 2),
        Delivery::Replace(rrpc::encode(list("Future", 3)).unwrap(), 2),
    ] {
        let (client, tx) = connect("hub", "device", list("Alpha", 1));
        let names = client.watch_projects();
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
    let first = hub.watch_projects();
    assert_eq!(first.wait_through(Rev::new(1), Instant::now()), Err(Error::Timeout));
    let (client, _tx) = connect("hub", "device", list("Alpha", 1));
    hub.carry_on_to(&client);
    let mut driver = Driver::take();
    let second = hub.watch_projects();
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
    let names = hub.watch_projects();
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

    tx.send(batch(6, Edit::Removed("a".into()), vec![])).unwrap();
    assert!(previous.poll());
    old.inner.projects.get().unwrap().ended(true);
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
fn a_refused_records_subscription_invalidates_the_names_on_that_connection() {
    use protocol::client::ErrorCode;

    let (client, _) = stand_in_hub::pipe(|request| {
        Does::Answers(Box::new(stand_in_hub::refusing_every_start(&request, ErrorCode::Unauthorized, "revoked")))
    });
    let (_tx, rx) = flume::bounded(1);
    let link = ProjectLink::new("hub".into(), "device".into(), Link::new(list("Alpha", 1), rx), schedule);
    assert!(client.inner.projects.set(link).is_ok());
    let names = client.watch_projects();
    let mut driver = Driver::take();
    assert!(!driver.poll());
    assert!(names.current().unwrap().unwrap().fresh);

    let records = crate::RecordsFeed::start(&client);
    waiting::thread::until(
        Duration::from_secs(5),
        "the records refusal",
        || matches!(records.take_errors().first(), Some(crate::FollowError::Following(error)) if error.is_unauthorized()),
    );
    assert_eq!(names.current(), Err(Error::Unauthorized));
    client.disconnect();
}

#[test]
fn only_the_same_authenticated_scope_can_keep_names_while_waiting_for_a_replacement() {
    let (client, _tx) = connect("hub", "device", list("Alpha", 5));
    let hub = Hub::caught_up_on(&client);
    let names = hub.watch_projects();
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
    revoked.inner.projects.get().unwrap().ended(true);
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
fn a_revoked_activity_reply_clears_only_readers_still_on_that_connection_without_a_transport_reason() {
    use protocol::client::v7::ClientToHub;

    let (updates, stream) = flume::bounded(1);
    let connect = |name| {
        let (reply, replies) = flume::bounded(1);
        let link = Link { initial: list(name, 1), updates: stream.clone(), activity: Some(replies) };
        let (connection, _) =
            Connection::application(ClientToHub::client(link), None, stand_in_hub::Device, schedule).unwrap();
        (connection, reply)
    };
    let (first, first_reply) = connect("Old");
    let hub = Hub::caught_up_on(&first);
    let direct = first.watch_projects();
    let mut original = Driver::take();
    assert!(!original.poll());
    let names = hub.watch_projects();
    let mut previous = Driver::take();
    assert!(!previous.poll());
    assert!(direct.current().unwrap().unwrap().fresh);
    hub.set_in_use(false);

    let (second, second_reply) = connect("New");
    hub.carry_on_to(&second);
    let mut replacement = Driver::take();
    assert!(!replacement.poll());
    first_reply.send(Err(Error::Unauthorized)).unwrap();
    let within = Duration::from_secs(5);
    waiting::thread::until(within, "the revoked connection stayed open", || first.is_disconnected());
    assert_eq!(direct.current(), Err(Error::Unauthorized));
    let new = names.current().unwrap().unwrap();
    assert!(new.fresh);
    assert_eq!(*new.value, list("New", 1));
    assert!(!second.is_disconnected());

    second_reply.send(Err(Error::Unauthorized)).unwrap();
    hub.commands().finished().recv_timeout(within).unwrap();
    assert!(second.is_disconnected());
    assert_eq!(names.current(), Err(Error::Unauthorized));
    drop(updates);
}

#[test]
fn model_readers_wake_on_denial_and_retry_and_release_their_shared_driver() {
    use protocol::client::v7::ClientToHub;

    let (updates, stream) = flume::bounded(1);
    let link = Link::new(list("Alpha", 1), stream);
    let (connection, _) =
        Connection::application(ClientToHub::client(link), None, stand_in_hub::Device, schedule).unwrap();
    let hub = Hub::caught_up_on(&connection);
    let first = hub.watch_models(false).unwrap().unwrap();
    let second = connection.watch_models().unwrap();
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
    let retry = hub.watch_models(true).unwrap().unwrap();
    assert!(driver.running.upgrade().is_none());
    let mut fresh = Driver::take();
    assert!(!fresh.poll());
    drop((retry, first));
    assert!(second.changed().try_recv().is_ok());
    assert!(second.current().unwrap().unwrap().fresh);
    assert!(fresh.running.upgrade().is_some());
    drop(second);
    assert!(fresh.running.upgrade().is_none());
}
