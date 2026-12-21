#![cfg(unix)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use protocol::client::subscriptions::{Subject, Subscribe};
use protocol::client::{ClientRequest, ClientResponse, ReplyOutcome};

use super::{Following, Source};
use crate::client::{Connection, Result, Subscription, SubscriptionItem};
use crate::stand_in_hub;
use crate::stand_in_hub::{Does, listen, subscribed};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Seen {
    Resumed,
    Reconnected,
    /// Asked to do what was asked of it, with a connection or without.
    Asked {
        connected: bool,
    },
}

#[derive(Default)]
struct Wanted(Option<Instant>);

struct Made {
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Source for Made {
    type Held = Wanted;

    fn resume(&mut self, client: &Connection, _: &Mutex<Wanted>) -> Result<Subscription> {
        self.seen.lock().push(Seen::Resumed);
        client.follow(Subject::Terminal { id: "t".into() })
    }

    fn apply(&mut self, _: &Connection, _: &Mutex<Wanted>, _: SubscriptionItem) -> Result<bool> {
        Ok(false)
    }

    fn asked(&mut self, connection: Option<&Connection>, _: &Mutex<Wanted>, _: &dyn Fn()) -> Result<bool> {
        self.seen.lock().push(Seen::Asked { connected: connection.is_some() });
        Ok(false)
    }

    fn reconnected(&mut self) {
        self.seen.lock().push(Seen::Reconnected);
    }

    fn wanted_until(&self, held: &Mutex<Wanted>) -> Option<Instant> {
        held.lock().0
    }
}

fn start_hub(socket: &std::path::Path) -> flume::Receiver<ClientRequest> {
    let (asked, told) = flume::unbounded();
    listen(socket, move |request| {
        let does = if let ClientRequest::Subscribe(subscribe) = &request {
            subscribed(subscribe, |_, _| Vec::new())
        } else {
            Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::Ok)))
        };
        let _ = asked.send(request);
        does
    });
    told
}

fn starts(request: &ClientRequest) -> bool {
    let ClientRequest::Subscribe(Subscribe { stop, start }) = request else { return false };
    stop.is_empty() && matches!(start.as_slice(), [one] if one.subject == Subject::Terminal { id: "t".into() })
}

fn next(asked: &flume::Receiver<ClientRequest>, what: &str) -> ClientRequest {
    asked.recv_timeout(waiting::LIMIT).unwrap_or_else(|_| panic!("{what} never came"))
}

fn want_until(follow: &Following<Wanted>, until: Option<Instant>) {
    follow.quietly(|wanted| wanted.0 = until);
    follow.wake();
}

#[test]
fn a_source_not_wanted_is_let_go_until_it_is_wanted_again_on_the_connection_it_then_has() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("first.sock"), dir.path().join("second.sock"));
    let (first_asked, second_asked) = (start_hub(&first), start_hub(&second));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let made = Made { seen: seen.clone() };
    let follow =
        Following::start(Some(&stand_in_hub::connect_at(&first, "test").unwrap()), Wanted::default(), move || made);
    assert!(starts(&next(&first_asked, "the first watch")));

    // `Following` expires `wanted_until` via `flume::Selector::wait_deadline`, which takes `std::time::Instant` with no
    // injectable clock.
    want_until(&follow, Some(Instant::now() + Duration::from_millis(50)));
    let let_go = next(&first_asked, "letting go once it wasn't wanted");
    follow.reconnect(&stand_in_hub::connect_at(&second, "test").unwrap());
    waiting::thread::wait("the new connection was never asked on", || {
        seen.lock().ends_with(&[Seen::Reconnected, Seen::Asked { connected: true }])
    });
    let after_reconnecting = seen.lock().clone();
    want_until(&follow, None);
    let watched_again = next(&second_asked, "the watch once it was wanted again");

    assert!(
        matches!(&let_go, ClientRequest::Subscribe(Subscribe { stop, start }) if stop.len() == 1 && start.is_empty())
    );
    assert_eq!(after_reconnecting.iter().filter(|seen| **seen == Seen::Resumed).count(), 1, "{after_reconnecting:?}");
    assert!(starts(&watched_again), "{watched_again:?}");
}

/// Resumes on each connection only once a test lets it, so a test can hold it partway.
struct Gated {
    entered: flume::Sender<()>,
    gate: flume::Receiver<()>,
}

impl Source for Gated {
    type Held = Wanted;

    fn resume(&mut self, client: &Connection, _: &Mutex<Wanted>) -> Result<Subscription> {
        let _ = self.entered.send(());
        let _ = self.gate.recv();
        client.follow(Subject::Terminal { id: "t".into() })
    }

    fn apply(&mut self, _: &Connection, _: &Mutex<Wanted>, _: SubscriptionItem) -> Result<bool> {
        Ok(false)
    }

    fn asked(&mut self, _: Option<&Connection>, _: &Mutex<Wanted>, _: &dyn Fn()) -> Result<bool> {
        Ok(false)
    }
}

/// A second connection is handed over while it's still catching up on the first.
#[test]
fn a_follow_says_it_has_caught_up_only_on_the_newest_connection() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("first.sock"), dir.path().join("second.sock"));
    let (_first_asked, _second_asked) = (start_hub(&first), start_hub(&second));
    let (entered, resuming) = flume::unbounded();
    let (open, gate) = flume::unbounded();
    let gated = Gated { entered, gate };
    let follow =
        Following::start(Some(&stand_in_hub::connect_at(&first, "test").unwrap()), Wanted::default(), move || gated);
    resuming.recv_timeout(waiting::LIMIT).expect("it never resumed on the first");

    follow.reconnect(&stand_in_hub::connect_at(&second, "test").unwrap());
    open.send(()).unwrap();
    resuming.recv_timeout(waiting::LIMIT).expect("it never resumed on the second");
    let while_the_second_catches_up = follow.connected();
    open.send(()).unwrap();

    assert!(!while_the_second_catches_up, "caught up, as the first said, while the second catches up");
    waiting::thread::wait("it never caught up on the second", || follow.connected());
}
