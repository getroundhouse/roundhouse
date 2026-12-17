use std::path::Path;
use std::time::Duration;

use protocol::client::subscriptions::{LogFrom, Subject};
use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, HubFrame, ReplyOutcome, log};
use protocol::event::{EventBody, NoticeLevel, SessionEvent};
use protocol::model::{Place, Seq, Session, SubagentId};

use super::super::{OpenSession, View};
use super::follows_session;
use crate::session_log::Row;
use crate::stand_in_hub::{Does, StandIn, subscribed};
use crate::{Hub, stand_in_hub};

/// The agent's events at the odd `seq`s and a subagent's at the even ones, so no event but the first has its `seq` as
/// its place. Each says the build of the hub that served it.
fn recorded(seq: u64, build: &str) -> SessionEvent {
    let (subagent, place) = if seq.is_multiple_of(2) {
        (Some("call".into()), Place::new(seq / 2))
    } else {
        (None, Place::new(seq.div_ceil(2)))
    };
    let message = format!("{seq} from {build}");
    let body = EventBody::Notice { level: NoticeLevel::Info, message, subagent: None };
    SessionEvent { subagent, place, ..protocol::fixtures::event(Seq::new(seq), body) }
}

const LAST_SEQ: u64 = 5;
const OWN: [u64; 3] = [1, 3, 5];
const THE_SUBAGENTS: [u64; 2] = [2, 4];

/// Serves the session's events up to `last`, by place, and refuses whatever else it's asked.
fn start_hub(socket: &Path, build: &'static str, last: u64) -> flume::Receiver<ClientRequest> {
    let placed_from = move |subagent: &Option<SubagentId>, from: Place| {
        let of = |event: &SessionEvent| event.subagent == *subagent;
        let events: Vec<SessionEvent> = (1..=last).map(|seq| recorded(seq, build)).filter(of).collect();
        let last = events.last().map_or(Place::default(), |event| event.place);
        (events.into_iter().filter(|event| event.place >= from).collect::<Vec<_>>(), last)
    };
    let answers = |response| Does::Answers(Box::new(ReplyOutcome::Response(response)));
    let follows = move |subscription_id, from: Option<&LogFrom>| {
        let Some(LogFrom::Place { subagent, place }) = from else { return Vec::new() };
        let events = placed_from(subagent, *place).0;
        events.into_iter().map(|event| HubFrame::Event { subscription_id, event }).collect()
    };
    StandIn::of_build(build).listen(socket, move |request| {
        #[expect(clippy::wildcard_enum_match_arm, reason = "a hub refuses every request it doesn't know")]
        match request {
            ClientRequest::Subscribe(subscribe) if subscribe.start.is_empty() => Does::Nothing,
            ClientRequest::Subscribe(subscribe) => subscribed(&subscribe, |subscription_id, subject| match subject {
                Subject::Session { from, .. } => follows(subscription_id, from.as_ref()),
                _ => Vec::new(),
            }),
            ClientRequest::SessionReadPlaces(log::SessionReadPlaces { subagent, from_place, limit, .. }) => {
                let (events, last_place) = placed_from(&subagent, from_place);
                let events = events.into_iter().take(limit as usize).collect();
                answers(ClientResponse::PlacedEvents(log::PlacedEvents { events, last_place }))
            }
            _ => {
                let refused = ApiError::new(ErrorCode::Unsupported, "this hub doesn't know that request");
                Does::Answers(Box::new(ReplyOutcome::Error(refused)))
            }
        }
    })
}

fn held<T>(open: &OpenSession, of: impl Fn(&SessionEvent) -> T) -> Vec<Option<T>> {
    open.read(|log| {
        let row = |ix| match log.row(ix) {
            Row::Event(event) => Some(of(event)),
            Row::Unloaded => None,
        };
        Vec::from_fn(log.row_count(), row)
    })
}

fn rows(open: &OpenSession) -> Vec<Option<u64>> {
    held(open, |event| event.seq.get())
}

fn said(open: &OpenSession) -> Vec<Option<String>> {
    held(open, |event| {
        let EventBody::Notice { message, .. } = &event.body else { panic!("the hub records only notices") };
        message.clone()
    })
}

fn wait_until<T: PartialEq + std::fmt::Debug>(open: &OpenSession, read: impl Fn(&OpenSession) -> T, wanted: &T) {
    waiting::thread::until_ok(Duration::from_secs(10), || {
        let now = read(open);
        if now == *wanted { Ok(()) } else { Err(format!("never {wanted:?}, only {now:?}")) }
    });
}

fn wait_for(open: &OpenSession, seqs: &[u64]) {
    wait_until(open, rows, &seqs.iter().copied().map(Some).collect());
}

fn subscribed_from(request: &ClientRequest) -> Option<u64> {
    let LogFrom::Place { place, .. } = follows_session(request)? else { return None };
    Some(place.get())
}

fn first<T>(requests: &flume::Receiver<ClientRequest>, pick: impl Fn(&ClientRequest) -> Option<T>) -> T {
    loop {
        let request = requests.recv_timeout(Duration::from_secs(10)).expect("the request never came");
        if let Some(found) = pick(&request) {
            return found;
        }
    }
}

fn session() -> Session {
    Session { last_seq: Seq::new(LAST_SEQ), ..protocol::fixtures::session("s") }
}

/// After that, a hub of the same build is caught up with from one past the last event the view holds.
#[test]
fn an_open_view_reads_its_events_again_from_a_hub_of_another_build_once() {
    let cases = [(View::Own, OWN.as_slice()), (View::Subagent("call".into()), THE_SUBAGENTS.as_slice())];
    for (view, held) in cases {
        let dir = tempfile::tempdir().unwrap();
        let socket = |name: &str| dir.path().join(name);
        start_hub(&socket("before.sock"), "1", LAST_SEQ);
        start_hub(&socket("after.sock"), "2", LAST_SEQ);
        let asked = start_hub(&socket("again.sock"), "2", LAST_SEQ);
        let client = stand_in_hub::connect_at(&socket("before.sock"), "test").unwrap();
        let hub = Hub::caught_up_on(&client);
        let open = hub.open_session(&session(), view.clone());
        wait_for(&open, held);

        hub.carry_on_to(&stand_in_hub::connect_at(&socket("after.sock"), "test").unwrap());

        let again: Vec<Option<String>> = held.iter().map(|seq| Some(format!("{seq} from 2"))).collect();
        wait_until(&open, said, &again);
        hub.carry_on_to(&stand_in_hub::connect_at(&socket("again.sock"), "test").unwrap());
        let next = u64::try_from(held.len()).unwrap() + 1;
        assert_eq!(first(&asked, subscribed_from), next, "{view:?} carries on from the last it holds");
    }
}

#[test]
fn a_shorter_history_on_the_same_build_replaces_the_old_rows_and_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let (before, after) = (dir.path().join("before.sock"), dir.path().join("after.sock"));
    start_hub(&before, "1", LAST_SEQ);
    let asked = start_hub(&after, "1", 1);
    let client = stand_in_hub::connect_at(&before, "test").unwrap();
    let hub = Hub::caught_up_on(&client);
    let open = hub.open_session(&session(), View::Own);
    wait_for(&open, &OWN);
    let previous = open.version();

    hub.carry_on_to(&stand_in_hub::connect_at(&after, "test").unwrap());
    assert_eq!(first(&asked, subscribed_from), 1);
    wait_for(&open, &[1]);
    open.read(|log| {
        assert_eq!(log.row_of(Seq::new(5)), None);
        assert!(log.events_added() > previous.events_added());
        assert!(log.outline_changes() > previous.outline_changes());
    });
    assert_eq!(previous.row_count(), OWN.len());
}

/// The new hub's events go more than a page further than those the view held, as when the agent went on while the
/// hub restarted.
#[test]
fn an_open_view_reads_its_events_again_as_far_as_the_new_hub_has_them() {
    let dir = tempfile::tempdir().unwrap();
    let (before, after) = (dir.path().join("before.sock"), dir.path().join("after.sock"));
    // The agent's own events are every other one, so 740 of them, then 755, and the one in row 300 is at 601.
    start_hub(&before, "1", 1480);
    start_hub(&after, "2", 1510);
    let client = stand_in_hub::connect_at(&before, "test").unwrap();
    let hub = Hub::caught_up_on(&client);
    let open = hub.open_session(&session(), View::Own);
    let row_300 = |open: &OpenSession| said(open).get(300).cloned().flatten();
    open.want(300..301, Some(300));
    wait_until(&open, row_300, &Some("601 from 1".into()));

    hub.carry_on_to(&stand_in_hub::connect_at(&after, "test").unwrap());
    open.want(300..301, Some(300));

    wait_until(&open, row_300, &Some("601 from 2".into()));
}
