use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use protocol::client::ClientRequest;
use protocol::client::connection::{Activity, ActivityOutcome};
use protocol::client::v7::ClientToHub;
use rrpc::{Error, Link, Pending, Result};

use super::stand_ins::{NEVER, Tries, doesnt_know, listing};
use crate::link::{Link as HubLink, LinkState, Waits};
use crate::stand_in_hub::{self, Does};
use crate::{ClientError, Connection, Hub};

struct Report {
    activity: Activity,
    deadline: Instant,
    reply: flume::Sender<Result<Vec<u8>>>,
}

impl Report {
    fn applied(self) {
        self.reply.send(rrpc::encode(ActivityOutcome::Applied)).unwrap();
    }
}

struct Window {
    connection: Connection,
    reports: flume::Receiver<Report>,
    full: Arc<AtomicBool>,
}

impl Window {
    fn new() -> Self {
        let (sent, reports) = flume::unbounded();
        let full = Arc::new(AtomicBool::new(false));
        let client = ClientToHub::client(Peer { sent, full: full.clone() });
        let (connection, _) = Connection::application_with_scheduler(
            client,
            None,
            stand_in_hub::Device,
            crate::client::queries::schedule,
        )
        .unwrap();
        Self { connection, reports, full }
    }

    fn next(&self, expected: Activity) -> Report {
        let report = self.reports.recv_timeout(waiting::LIMIT).unwrap();
        assert_eq!(report.activity, expected);
        report
    }
}

struct Peer {
    sent: flume::Sender<Report>,
    full: Arc<AtomicBool>,
}

impl Link for Peer {
    fn enqueue(&self, request: rrpc::Request) -> Result<Pending<Vec<u8>>> {
        assert_eq!(request.method.name, "Connection.set_activity");
        assert!(request.order.is_some());

        let deadline = request.deadline.unwrap();
        let (activity,) = rrpc::decode(&request.input)?;
        let (reply, result) = flume::bounded(1);
        self.sent.send(Report { activity, deadline, reply }).unwrap();
        if self.full.swap(false, Ordering::SeqCst) {
            return Err(Error::Overloaded);
        }
        Ok(Pending::new(deadline, Box::pin(async move { result.recv_async().await.map_err(|_| Error::Disconnected)? })))
    }

    fn exchange(&self, request: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
        assert_eq!(request.method.name, "Workspaces.list");
        Box::pin(async { Err(Error::Unsupported) })
    }
}

#[test]
fn a_slow_idle_call_cannot_delay_in_use_and_its_timeout_only_ends_the_original_link() {
    let first = Window::new();
    let hub = Hub::caught_up_on(&first.connection);
    let idle = hub.report_in_use(false).unwrap();
    let held = first.next(Activity::Idle);
    let active = hub.report_in_use(true).unwrap();
    first.next(Activity::InUse).applied();
    active.wait().unwrap();
    assert!(hub.commands().finished().try_recv().is_ok(), "activity held up exit");
    let next = Window::new();
    hub.carry_on_to(&next.connection);

    held.reply.send(Err(Error::Timeout)).unwrap();
    assert!(matches!(idle.wait(), Err(ClientError::Rpc(Error::Timeout))));
    assert!(first.connection.is_disconnected());
    assert!(!next.connection.is_disconnected());
    assert!(next.reports.is_empty());

    let idle = hub.report_in_use(false).unwrap();
    drop(next.next(Activity::Idle));
    assert!(matches!(idle.wait(), Err(ClientError::Rpc(Error::Disconnected))));
    assert!(next.connection.is_disconnected());
    assert!(hub.report_in_use(true).is_none());
    let last = Window::new();
    hub.carry_on_to(&last.connection);
    assert!(last.reports.is_empty());
}

#[test]
fn local_and_remote_overload_cannot_leave_an_active_window_idle() {
    let window = Window::new();
    let hub = Hub::caught_up_on(&window.connection);
    let idle = hub.report_in_use(false).unwrap();
    window.next(Activity::Idle).applied();
    idle.wait().unwrap();

    window.full.store(true, Ordering::SeqCst);
    let active = hub.report_in_use(true).unwrap();
    let local = window.next(Activity::InUse);
    assert!(local.reply.is_disconnected());
    let refused = window.next(Activity::InUse);
    refused.reply.send(Err(Error::Overloaded)).unwrap();
    let sent = window.next(Activity::InUse);
    assert_eq!(sent.deadline, local.deadline);
    sent.applied();
    active.wait().unwrap();
    assert!(!window.connection.is_disconnected());

    let idle = hub.report_in_use(false).unwrap();
    let old = window.next(Activity::Idle);
    let active = hub.report_in_use(true).unwrap();
    window.next(Activity::InUse).applied();
    active.wait().unwrap();
    old.reply.send(Err(Error::Overloaded)).unwrap();
    assert!(matches!(idle.wait(), Err(ClientError::Rpc(Error::Overloaded))));
    assert!(window.reports.is_empty());
    assert!(!window.connection.is_disconnected());
}

#[test]
fn a_hub_that_does_not_understand_activity_keeps_its_default_and_the_connection() {
    let window = Window::new();
    let hub = Hub::caught_up_on(&window.connection);
    let idle = hub.report_in_use(false).unwrap();
    window.next(Activity::Idle).reply.send(Err(Error::Unsupported)).unwrap();
    assert!(idle.wait().unwrap_err().is_unsupported());
    assert!(!window.connection.is_disconnected());
    assert!(window.reports.is_empty());
}

#[test]
fn late_json_records_cannot_make_the_new_connection_ready_while_it_reports_activity() {
    let (release, held) = flume::bounded(1);
    let (first, heard) = stand_in_hub::pipe(move |request| {
        if let ClientRequest::Subscribe(subscribe) = &request {
            Does::After(held.clone(), Box::new(listing(subscribe)))
        } else {
            doesnt_know()
        }
    });
    let window = Window::new();
    let next = Window::new();
    let tries = Tries::of(vec![Ok(first), Ok(window.connection.clone()), Ok(next.connection.clone())]);
    let link = HubLink::start_waiting(tries, Waits::retrying(NEVER, NEVER));
    let hub = link.hub();
    waiting::thread::wait("the first link never subscribed", || {
        hub.records().is_some() && heard.try_iter().any(|r| matches!(r, ClientRequest::Subscribe(_)))
    });
    let old = hub.records().unwrap();
    hub.set_in_use(false);

    // The old connection stays alive while the app prepares its replacement.
    link.connect_after(|_| Ok(()));
    window.next(Activity::Idle).applied();
    release.send(()).unwrap();
    waiting::thread::wait("the old feed never caught up", || {
        old.connected() && (!old.changed().is_empty() || hub.caught_up())
    });
    link.sync_for_test();
    assert!(matches!(link.state(), LinkState::CatchingUp));
    assert!(!hub.caught_up());
    assert!(hub.records().is_none());

    // The records feed can't tell the link about a failed report on this connection.
    hub.set_in_use(true);
    drop(window.next(Activity::InUse));
    waiting::thread::wait("activity never disconnected the link", || window.connection.is_disconnected());
    hub.set_in_use(false);
    next.next(Activity::Idle).applied();
    assert!(!next.connection.is_disconnected());

    hub.set_in_use(true);
    let held = next.next(Activity::InUse);
    let closed = next.connection.application_closed().unwrap().clone();
    drop((next, link));
    assert_eq!(closed.recv_timeout(waiting::LIMIT), Err(flume::RecvTimeoutError::Disconnected));
    held.applied();
}
