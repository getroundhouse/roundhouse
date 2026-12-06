// Against stand-in hubs on Unix sockets.
#![cfg(unix)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use protocol::client::listed::Listed;
use protocol::client::subscriptions::Follow;
use protocol::client::{
    ApiError, CLIENT_PROTOCOL_VERSION, ClientRequest, ErrorCode, HubFrame, HubRefusing, ReplyOutcome,
};
use protocol::versions::Versions;

use super::*;
use crate::stand_in_hub::{self, Does};
use crate::{ClientError, Connection};

const TIMEOUT: Duration = Duration::from_secs(10);
/// Longer than any test runs, so a test that passes didn't wait.
const NEVER: Duration = Duration::from_secs(600);

/// Each try gets the next result, in turn. Once they've all been tried, each try fails as a hub that can't be reached
/// does.
#[derive(Clone, Default)]
struct Tries {
    next: Arc<Mutex<Vec<Result<Connection, ClientError>>>>,
    /// When each try was made, and what was done first, as `after` said.
    made: Arc<Mutex<Vec<(Instant, &'static str)>>>,
}

impl Tries {
    fn of(each: Vec<Result<Connection, ClientError>>) -> Tries {
        let tries = Tries::default();
        tries.next.lock().extend(each.into_iter().rev());
        tries
    }

    fn count(&self) -> usize {
        self.made.lock().len()
    }
}

impl Connect for Tries {
    type With = usize;
    type Failure = String;

    fn connect(&mut self) -> Result<(Connection, usize), Refused<String>> {
        self.made.lock().push((Instant::now(), "try"));
        let which = self.count();
        match self.next.lock().pop().unwrap_or(Err(ClientError::Disconnected)) {
            Ok(client) => Ok((client, which)),
            Err(error) => Err(Refused::by(&error, error.to_string())),
        }
    }

    fn lost(&self, lost: &Lost) -> String {
        lost.to_string()
    }
}

/// Goes when it's asked for its repositories, which a test asks for to lose the connection.
fn hub(socket: &Path) -> Connection {
    stand_in_hub::connect(socket, |request| {
        let answer = if let ClientRequest::Subscribe(subscribe) = &request {
            return stand_in_hub::subscribed(subscribe, |subscription_id, _| {
                vec![HubFrame::Listed { subscription_id, listed: Listed::Hub(Box::default()) }]
            });
        } else if request == ClientRequest::AgentList {
            ReplyOutcome::Error(ApiError::new(ErrorCode::Unsupported, "refused"))
        } else if request == ClientRequest::RepoList {
            return Does::HangsUp;
        } else {
            return Does::Nothing;
        };
        Does::Answers(Box::new(answer))
    })
}

/// Goes as it's next asked something, before it has said where its records stand.
fn hub_that_goes_as_it_lists(socket: &Path) -> Connection {
    stand_in_hub::connect(socket, |request| {
        let ClientRequest::Subscribe(subscribe) = &request else { return Does::HangsUp };
        stand_in_hub::subscribed(subscribe, |_, _| Vec::new())
    })
}

fn silent_hub(socket: &Path) -> Connection {
    stand_in_hub::connect(socket, |_| Does::Nothing)
}

fn refused(code: ErrorCode) -> ClientError {
    ClientError::Api(ApiError::new(code, "refused"))
}

/// The refusal of a hub that speaks `speaks`, or that doesn't say what it speaks.
fn across_a_break(speaks: Option<Versions>) -> ClientError {
    let said = |speaks| ApiError::versions_differ("refused", HubRefusing { version: "0.1.9".into(), speaks });
    speaks.map_or_else(|| refused(ErrorCode::VersionMismatch), |speaks| said(speaks).into())
}

fn ready_on<C: Connect>(link: &Link<C>, which: &str) {
    waiting::thread::until(TIMEOUT, format!("never ready on {which}"), || link.state().is_ready());
}

#[spec_link::spec("hubs.md", "an-app-whose-connection-to-its-hub-goes-connects-again-by-itself")]
#[test]
fn the_wait_before_trying_again_doubles_from_a_second_up_to_thirty() {
    let waits: Vec<u64> = (0..8).map(|failures| Waits::EVERY_CLIENT.before_try(failures).as_secs()).collect();

    assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30, 30]);
}

/// An older hub is retried, since someone may update it.
#[spec_link::spec(
    "hubs.md",
    "when-only-a-person-can-fix-what-stops-the-connection-the-app-says-what-to-do-and-waits-for-them"
)]
#[spec_link::spec(
    "hubs.md",
    "across-a-protocol-break-with-a-paired-hub-the-app-says-whether-the-hub-or-the-app-needs-updating"
)]
#[test]
fn only_what_trying_again_cant_fix_needs_a_person() {
    let newer = Versions { oldest: CLIENT_PROTOCOL_VERSION + 1, newest: CLIENT_PROTOCOL_VERSION + 2 };
    let older = Versions { oldest: CLIENT_PROTOCOL_VERSION - 2, newest: CLIENT_PROTOCOL_VERSION - 1 };
    let cases = [
        ("a key the hub doesn't list", refused(ErrorCode::Unauthorized), true),
        ("no key to dial with", ClientError::NoKey("refused".into()), true),
        ("a protocol break from a newer hub", across_a_break(Some(newer)), true),
        ("a protocol break from an older hub", across_a_break(Some(older)), false),
        ("a protocol break from a hub that doesn't say what it speaks", across_a_break(None), false),
        ("unreachable", ClientError::Io(std::io::ErrorKind::ConnectionRefused.into()), false),
        ("gone", ClientError::Disconnected, false),
        ("refused otherwise", refused(ErrorCode::Internal), false),
        ("a reply it didn't expect", ClientError::Unexpected("odd".into()), false),
    ];

    for (name, error, needs_a_person) in cases {
        assert_eq!(error.needs_a_person(), needs_a_person, "{name}");
    }
}

#[spec_link::spec("hubs.md", "an-app-whose-connection-to-its-hub-goes-connects-again-by-itself")]
#[test]
fn a_failure_trying_again_may_fix_is_tried_again_after_each_wait() {
    let tries = Tries::of(Vec::new());
    let waits = Waits::retrying(Duration::from_millis(20), Duration::from_millis(80));

    let link = Link::start_waiting(tries.clone(), waits);

    waiting::thread::until(TIMEOUT, "it stopped trying", || tries.count() == 5);
    let made: Vec<Instant> = tries.made.lock().iter().map(|(at, _)| *at).collect();
    let gaps: Vec<Duration> = made.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let least = [20, 40, 80, 80].map(Duration::from_millis);
    assert!(gaps.iter().zip(least).all(|(gap, least)| *gap >= least), "{gaps:?}");
    assert!(matches!(link.state(), LinkState::Waiting(_) | LinkState::Connecting(Some(_))));
}

#[spec_link::spec(
    "hubs.md",
    "when-only-a-person-can-fix-what-stops-the-connection-the-app-says-what-to-do-and-waits-for-them"
)]
#[test]
fn a_failure_only_a_person_can_fix_waits_until_the_link_is_asked_to_connect() {
    let dir = tempfile::tempdir().unwrap();
    let tries = Tries::of(vec![Err(refused(ErrorCode::Unauthorized)), Ok(hub(&dir.path().join("hub.sock")))]);
    let link = Link::start_waiting(tries.clone(), Waits::retrying(Duration::ZERO, Duration::ZERO));
    waiting::thread::until(TIMEOUT, "it never stopped", || matches!(link.state(), LinkState::Stopped(_)));
    waiting::thread::for_what_mustnt_happen(Duration::from_millis(100));
    assert_eq!(tries.count(), 1, "tried again by itself");

    link.connect_now();

    ready_on(&link, "the second try");
}

#[spec_link::spec("hubs.md", "an-app-whose-connection-to-its-hub-goes-connects-again-by-itself")]
#[test]
fn a_connection_that_goes_is_made_again_at_once_and_the_records_carry_on_on_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (hub(&dir.path().join("first.sock")), hub(&dir.path().join("second.sock")));
    let tries = Tries::of(vec![Ok(first.clone()), Ok(second)]);
    let link = Link::start_waiting(tries.clone(), Waits::retrying(NEVER, NEVER));
    ready_on(&link, "the first");
    let which = link.take_connected().unwrap();
    let feed = link.hub().records().unwrap();

    let _ = first.repo_list();

    waiting::thread::until(TIMEOUT, "never connected again", || tries.count() == 2);
    ready_on(&link, "the second");
    assert_eq!((which, link.take_connected()), (1, Some(2)));
    assert!(feed.connected(), "the same records, on the new connection");
}

#[spec_link::spec("hubs.md", "an-app-whose-connection-to-its-hub-goes-connects-again-by-itself")]
#[test]
fn a_new_connection_that_closes_before_catching_up_is_made_again_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let goes = hub_that_goes_as_it_lists(&dir.path().join("first.sock"));
    let tries = Tries::of(vec![Ok(goes), Ok(hub(&dir.path().join("second.sock")))]);

    let link = Link::start_waiting(tries.clone(), Waits::retrying(NEVER, NEVER));

    ready_on(&link, "the second");
    assert_eq!(tries.count(), 2);
}

#[spec_link::spec("hubs.md", "an-app-whose-connection-to-its-hub-goes-connects-again-by-itself")]
#[test]
fn a_new_connection_that_doesnt_catch_up_in_time_is_dropped_and_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let silent = silent_hub(&dir.path().join("first.sock"));
    let tries = Tries::of(vec![Ok(silent), Ok(hub(&dir.path().join("second.sock")))]);
    let waits = Waits::retrying(Duration::ZERO, Duration::ZERO).catching_up_within(Duration::from_millis(100));

    let link = Link::start_waiting(tries.clone(), waits);

    ready_on(&link, "the second");
    assert_eq!(tries.count(), 2);
    assert_eq!(Waits::EVERY_CLIENT.catch_up(), Duration::from_secs(10), "how long a new connection has to catch up");
}

#[test]
fn what_comes_before_connecting_again_is_done_before_any_try() {
    let dir = tempfile::tempdir().unwrap();
    let tries = Tries::of(vec![Err(refused(ErrorCode::Unauthorized)), Ok(hub(&dir.path().join("hub.sock")))]);
    let link = Link::start_waiting(tries.clone(), Waits::retrying(Duration::ZERO, Duration::ZERO));
    waiting::thread::until(TIMEOUT, "it never stopped", || matches!(link.state(), LinkState::Stopped(_)));
    let made = tries.made.clone();

    link.connect_after(move |_| {
        made.lock().push((Instant::now(), "first"));
        Ok(())
    });

    ready_on(&link, "the try after");
    let order: Vec<&str> = tries.made.lock().iter().map(|(_, what)| *what).collect();
    assert_eq!(order, ["try", "first", "try"]);
}

#[test]
fn what_comes_before_connecting_again_failing_waits_for_a_person() {
    let tries = Tries::of(vec![Err(refused(ErrorCode::Unauthorized))]);
    let link = Link::start_waiting(tries.clone(), Waits::retrying(Duration::ZERO, Duration::ZERO));
    waiting::thread::until(TIMEOUT, "it never stopped", || matches!(link.state(), LinkState::Stopped(_)));

    link.connect_after(|_| Err("couldn't stop it".to_string()));

    waiting::thread::until(
        TIMEOUT,
        "never said why",
        || matches!(link.state(), LinkState::Stopped(why) if why == "couldn't stop it"),
    );
    assert_eq!(tries.count(), 1);
}

/// Lists its records once `list` is sent something, and sends nothing of any other level, such as a terminal, which a
/// test opens to hear when what's open has been carried on to it.
fn hub_listing_after(socket: &Path, list: flume::Receiver<()>) -> (Connection, flume::Receiver<ClientRequest>) {
    let heard = stand_in_hub::listen(socket, move |request| {
        let ClientRequest::Subscribe(subscribe) = &request else {
            return Does::Answers(Box::new(ReplyOutcome::Error(ApiError::new(ErrorCode::Unsupported, "refused"))));
        };
        let of_the_hub = subscribe.start.iter().any(|start| start.follow == Follow::Hub);
        let listed = stand_in_hub::subscribed(subscribe, |subscription_id, _| {
            Vec::from_iter(
                of_the_hub.then(|| HubFrame::Listed { subscription_id, listed: Listed::Hub(Box::default()) }),
            )
        });
        if of_the_hub { Does::After(list.clone(), Box::new(listed)) } else { listed }
    });
    (Connection::connect(socket, "test").unwrap(), heard)
}

fn follows(request: &ClientRequest, follow: impl Fn(&Follow) -> bool) -> bool {
    matches!(request, ClientRequest::Subscribe(subscribe) if subscribe.start.iter().any(|start| follow(&start.follow)))
}

#[test]
fn a_connection_made_while_the_one_before_catches_up_is_caught_up_on_only_once_its_own_list_is_in() {
    let dir = tempfile::tempdir().unwrap();
    // The first lists its records at once, and answers what it offers only once the test lets it, so the records are
    // on their way to catching up on it, with its list in, as the next connection is made.
    let (offer, offered) = flume::bounded(1);
    let first_socket = dir.path().join("first.sock");
    let first_heard = stand_in_hub::listen(&first_socket, move |request| {
        if let ClientRequest::Subscribe(subscribe) = &request {
            stand_in_hub::subscribed(subscribe, |subscription_id, _| {
                vec![HubFrame::Listed { subscription_id, listed: Listed::Hub(Box::default()) }]
            })
        } else if request == ClientRequest::AgentList {
            let refused = ReplyOutcome::Error(ApiError::new(ErrorCode::Unsupported, "refused"));
            Does::After(offered.clone(), Box::new(Does::Answers(Box::new(refused))))
        } else {
            Does::Nothing
        }
    });
    let first = Connection::connect(&first_socket, "test").unwrap();
    let (list, listed) = flume::bounded(1);
    let (next, next_heard) = hub_listing_after(&dir.path().join("next.sock"), listed);
    let link = Link::start_waiting(Tries::of(vec![Ok(first), Ok(next)]), Waits::retrying(NEVER, NEVER));
    let hub = link.hub();
    let _terminal = hub.open_terminal(&"t".into());
    waiting::thread::until(TIMEOUT, "the first never asked what it offers", || {
        first_heard.try_iter().any(|request| request == ClientRequest::AgentList)
    });

    // Without letting the first go, as a hub that's being stopped is kept for the stopping. The terminal, carried on
    // after the records, says the next connection has been handed to them.
    link.connect_after(|_| Ok(()));
    waiting::thread::until(TIMEOUT, "what's open was never carried on to the next", || {
        next_heard.try_iter().any(|request| follows(&request, |follow| matches!(follow, Follow::Terminal { .. })))
    });
    offer.send(()).unwrap();
    waiting::thread::until(TIMEOUT, "the records were never followed on the next", || {
        next_heard.try_iter().any(|request| follows(&request, |follow| *follow == Follow::Hub))
    });
    let (records, caught_up) = (hub.records().unwrap().connected(), hub.caught_up());
    list.send(()).unwrap();

    assert!(
        !records,
        "the records said they'd caught up, as on the first connection, while the next one's list was held"
    );
    assert!(!caught_up, "caught up on the next while its list was held");
    waiting::thread::until(TIMEOUT, "never caught up once its list was in", || hub.caught_up());
}

/// Following the records can fail on a connection that caught up, and the link tries again unless only a person can fix
/// why, as it does a failure to connect.
#[spec_link::spec("hubs.md", "an-app-whose-connection-to-its-hub-goes-connects-again-by-itself", unconfirmed)]
#[test]
fn what_stops_the_records_being_followed_is_tried_again_unless_only_a_person_can_fix_it() {
    let following = |error| Lost::Following(crate::FollowError::Following(error));
    let asked = |error| Lost::Following(crate::FollowError::Asked(error));
    let cases = [
        ("following, unreachable", following(ClientError::Disconnected), true),
        ("following, a key the hub doesn't list", following(refused(ErrorCode::Unauthorized)), false),
        ("what was asked, refused otherwise", asked(refused(ErrorCode::Internal)), true),
        ("what was asked, a key the hub doesn't list", asked(refused(ErrorCode::Unauthorized)), false),
        ("not caught up in time", Lost::CatchingUp, true),
    ];

    for (name, lost, again) in cases {
        assert_eq!(lost.again(), again, "{name}");
    }
}

#[spec_link::spec("hubs.md", "an-app-whose-connection-to-its-hub-goes-connects-again-by-itself", unconfirmed)]
#[test]
fn a_connection_dropped_for_not_catching_up_waits_before_the_next_try() {
    let dir = tempfile::tempdir().unwrap();
    let silent = silent_hub(&dir.path().join("first.sock"));
    let tries = Tries::of(vec![Ok(silent), Ok(hub(&dir.path().join("second.sock")))]);
    let waits = Waits::retrying(NEVER, NEVER).catching_up_within(Duration::from_millis(50));

    let link = Link::start_waiting(tries.clone(), waits);

    waiting::thread::until(TIMEOUT, "never dropped", || matches!(link.state(), LinkState::Waiting(_)));
    waiting::thread::for_what_mustnt_happen(Duration::from_millis(200));
    assert_eq!(tries.count(), 1, "tried again at once");
}

/// Whether the connection there is has gone without a word, as a phone's does while it sleeps, isn't known, so it's let
/// go, and the waits start from the first again.
#[spec_link::spec("hubs.md", "an-app-whose-connection-to-its-hub-goes-connects-again-by-itself", unconfirmed)]
#[test]
fn asking_to_connect_drops_the_connection_there_is_and_starts_the_waits_over() {
    let dir = tempfile::tempdir().unwrap();
    let first = hub(&dir.path().join("first.sock"));
    let tries = Tries::of(vec![Ok(first.clone())]);
    // Doubling from a millisecond, so the wait after the eleventh failure in a row is over a second.
    let link = Link::start_waiting(tries.clone(), Waits::retrying(Duration::from_millis(1), NEVER));
    ready_on(&link, "the first");

    link.connect_now();
    waiting::thread::until(TIMEOUT, "the first was never let go", || first.is_disconnected());
    waiting::thread::until(TIMEOUT, "never failed eleven times in a row", || tries.count() >= 12);
    let before = tries.count();
    link.connect_now();

    waiting::thread::until(Duration::from_millis(500), "the waits didn't start over", || tries.count() >= before + 2);
}
