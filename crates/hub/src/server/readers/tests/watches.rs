use std::task::{Poll, Waker};
use std::time::Instant;

use protocol::client::reader::{Document, ItemId, Order};
use protocol::client::transcripts::{Transcripts, TranscriptsClient};
use protocol::client::v7::ClientToHub;
use protocol::client::window::{CallGroup, Change, Delta, Filter, INITIAL_ITEMS, MAX_SIDE, ReaderId, Snapshot, Window};
use protocol::fixtures::events::{command, taken, text, user_prompt, within};
use protocol::model::{Place, RunId, Seq};
use rrpc::{Context, Delivery, Error, Source, Update};

use crate::hub::tests::{carried_on, flushed, hub_in, stand_in_worker, writing};
use crate::server::rpc::Service;
use crate::server::tests::{WAIT, application_session, revocable_service};
use crate::session::{Item, Origin};
use crate::store::tests::hold_reader;

pub(super) fn document() -> Document {
    Document { chat: "s".into(), child: None }
}

pub(super) fn anchor(seq: u64) -> Window {
    Window::Around { filter: Filter::Conversation, item: ItemId { seq: Seq::new(seq), member: 0 }, before: 0, after: 0 }
}

#[tokio::test]
async fn a_reader_belongs_to_just_one_watch_even_on_the_same_device() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let hidden = protocol::event::EventBody::AgentState { state: protocol::event::AgentRunState::Idle };
    hub.store().seed_events(&document().chat, &[(1, text("m", "hello")), (2, hidden)]).unwrap();
    let connection = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &connection);
    let (other, _revoke_other) = revocable_service(hub, &connection);
    let client_session = application_session(service, None);
    let client = TranscriptsClient::new(client_session.client());
    let foreign_session = application_session(other, None);
    let foreign = TranscriptsClient::new(foreign_session.client());

    let once = client.follow(document(), Window::LATEST).snapshot().await.unwrap();
    assert_eq!(client.move_window(once.reader, anchor(1), 1).await, Err(Error::Expired));
    let mut watch = client.follow(document(), Window::LATEST).at_least(1).watch().await.unwrap();
    let id = watch.initial.reader;
    let Update::Value(open) = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
    assert_eq!((open.window, open.generation), (Window::LATEST, 0));
    assert!(matches!(open.change, Change::Replace { newest, .. } if newest.len() == 1));
    let all = Window::Latest { count: INITIAL_ITEMS, filter: Filter::Diagnostics };
    let other = client.follow(document(), all).watch().await.unwrap();
    assert_ne!(id, other.initial.reader);
    assert_eq!(foreign.move_window(id, anchor(1), 1).await, Err(Error::Expired));
    let invalid = Window::At {
        filter: Filter::Conversation,
        position: protocol::model::Place::FIRST,
        before: MAX_SIDE + 1,
        after: 0,
    };
    assert_eq!(client.move_window(id, invalid, 1).await, Err(Error::TooLarge));

    for (generation, desired) in [(1, all), (2, Window::LATEST), (3, anchor(1)), (4, anchor(1))] {
        client.move_window(id, desired, generation).await.unwrap();
        let delta = tokio::time::timeout(WAIT, async {
            loop {
                let Update::Value(delta) = watch.next().await.unwrap() else { panic!() };
                if delta.generation == generation {
                    break delta;
                }
            }
        })
        .await
        .unwrap();
        assert_eq!((delta.window, delta.through), (desired, Seq::new(2)));
        let Change::Replace { newest, complete: true, .. } = delta.change else { panic!() };
        assert_eq!(newest.len(), if desired == all { 2 } else { 1 });
    }

    drop(watch);
    waiting::task::until_ok_async(WAIT, || async {
        match client.move_window(id, Window::LATEST, 5).await {
            Err(Error::Expired) => Ok(()),
            Ok(()) => Err("reader is still registered"),
            Err(error) => panic!("{error:?}"),
        }
    })
    .await;
    client.move_window(other.initial.reader, anchor(1), 1).await.unwrap();
}

// Drive the registered handler one delivery at a time so a save or move can land between any two batches.
pub(super) async fn open(service: &Service, window: Window, minimum: Option<u64>) -> (Snapshot, Source) {
    let method = ClientToHub::spec().method("Transcripts.follow").unwrap();
    let cx = Context::incoming(method, Instant::now() + WAIT, minimum, true).unwrap();
    let feed = service.follow(cx, document(), window).await.unwrap();
    let rrpc::Response::Feed { initial, through, next: Some(next), .. } = feed.response().unwrap() else { panic!() };
    let snapshot: Snapshot = rrpc::decode(&initial).unwrap();
    assert_eq!(through, snapshot.through.get());
    (snapshot, next)
}

pub(super) async fn next(source: &mut Source) -> Delta {
    let Delivery::Value(bytes, through) = tokio::time::timeout(WAIT, source()).await.unwrap().unwrap() else {
        panic!()
    };
    let delta: Delta = rrpc::decode(&bytes).unwrap();
    assert_eq!(through, delta.through.get());
    delta
}

pub(super) async fn request(service: &Service, reader: ReaderId, window: Window, generation: u64) -> rrpc::Result<()> {
    let method = ClientToHub::spec().method("Transcripts.move_window").unwrap();
    let cx = Context::incoming(method, Instant::now() + WAIT, None, false).unwrap();
    service.move_window(cx, reader, window, generation).await?.into_reply()
}

#[tokio::test]
async fn a_reopened_watch_discards_an_obsolete_read_and_ends_on_revocation() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.store().seed_events(&document().chat, &[(1, text("1", "first")), (2, text("2", "second"))]).unwrap();
    let client = hub.updates.clients.connection();
    let (service, revoke) = revocable_service(hub.clone(), &client);
    let (old, source) = open(&service, Window::LATEST, None).await;
    drop(source);
    let (fresh, mut source) = open(&service, Window::LATEST, Some(2)).await;
    assert_ne!(fresh.reader, old.reader);
    assert_eq!(next(&mut source).await.window, Window::LATEST);
    assert_eq!(request(&service, old.reader, anchor(1), 1).await, Err(Error::Expired));

    let mut pending = source();
    let mut cx = std::task::Context::from_waker(Waker::noop());
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    request(&service, fresh.reader, anchor(1), 1).await.unwrap();
    {
        let _held = hold_reader(hub.store());
        assert!(pending.as_mut().poll(&mut cx).is_pending());
        let moved = std::pin::pin!(request(&service, fresh.reader, anchor(2), 2));
        assert_eq!(moved.poll(&mut cx), Poll::Ready(Ok(())));
    }
    let Delivery::Value(bytes, _) = tokio::time::timeout(WAIT, pending).await.unwrap().unwrap() else { panic!() };
    let delta: Delta = rrpc::decode(&bytes).unwrap();
    assert_eq!((delta.window, delta.generation), (anchor(2), 2));
    assert!(matches!(delta.change, Change::Replace { .. }));

    let mut idle = source();
    assert!(idle.as_mut().poll(&mut cx).is_pending());
    revoke.send_replace(true);
    assert!(matches!(idle.as_mut().poll(&mut cx), Poll::Ready(Err(Error::Unauthorized))));
    assert_eq!(request(&service, fresh.reader, anchor(1), 3).await, Err(Error::Unauthorized));
}

#[tokio::test]
async fn continuous_writing_shares_deliveries_with_history() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let events: Vec<_> = (1..=INITIAL_ITEMS).map(|n| (i64::from(n), text(&n.to_string(), "earlier"))).collect();
    hub.store().seed_events(&document().chat, &events).unwrap();
    let run = RunId::new(1);
    let session = carried_on(&hub, &stand_in_worker(&hub), run);
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub, &client);
    session.send_item(Item::Tail { run, tail: writing(run, "now") }).await;
    flushed(&session).await;
    let (opening, mut source) = open(&service, Window::LATEST, None).await;
    assert_eq!(opening.writing.unwrap().tail, writing(run, "now"));

    let mut saved = 0;
    for n in 0..INITIAL_ITEMS {
        let tail = writing(run, &format!("now {n}"));
        session.send_item(Item::Tail { run, tail: tail.clone() }).await;
        flushed(&session).await;
        let delta = next(&mut source).await;
        let (count, current, complete) = match delta.change {
            Change::Writing(current) => {
                assert_eq!(n % 2, 0);
                (saved, current, false)
            }
            Change::Replace { newest, writing, complete, .. } => {
                assert_eq!(n, 1);
                assert_eq!(newest.last().unwrap().order.id.seq, opening.through);
                (newest.len(), writing, complete)
            }
            Change::Patch { order, writing, complete, .. } => {
                assert!(order.len() > saved);
                (order.len(), writing, complete)
            }
            other @ (Change::Covered | Change::Missing) => panic!("{other:?}"),
        };
        assert_eq!(current.unwrap().tail, tail);
        saved = count;
        if complete {
            break;
        }
    }
    assert_eq!(saved, usize::try_from(INITIAL_ITEMS).unwrap());
}

#[tokio::test]
async fn short_saves_move_waiting_prompts_without_resending_their_bodies() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut events = vec![(1, user_prompt("begin")), (2, taken(Seq::FIRST))];
    events.extend((3..INITIAL_ITEMS).map(|n| (i64::from(n), text(&n.to_string(), "saved"))));
    let prompt = Seq::new(u64::from(INITIAL_ITEMS));
    events.extend([(200, user_prompt("later")), (201, user_prompt("later too"))]);
    hub.store().seed_events(&document().chat, &events).unwrap();
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let (_, mut source) = open(&service, Window::LATEST, None).await;
    let (_, mut anchored) = open(&service, anchor(prompt.get()), None).await;
    let Change::Replace { newest, .. } = next(&mut anchored).await.change else { panic!() };
    assert_eq!(newest[0].order.id.seq, prompt);
    let capacity = usize::try_from(INITIAL_ITEMS).unwrap();
    assert_eq!(filled(&mut source).await, capacity);
    let live = hub.live_session(&document().chat).await.unwrap();

    for n in 0..8 {
        let (event, _) = live.record(Origin::Hub, text(&format!("new-{n}"), "saved"), None).await.unwrap();
        let delta = next(&mut source).await;
        assert_eq!(delta.through, event.seq);
        let Change::Patch { order, changed, complete: true, .. } = delta.change else { panic!() };
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].order.id.seq, event.seq);
        assert_eq!(order.len(), capacity);
        assert!(order.is_sorted());
        assert_eq!(order[capacity - 3], changed[0].order);
        let queued = &order[capacity - 2..];
        assert_eq!(queued[0].id.seq, prompt);
        assert_eq!(queued[1].id.seq, prompt.next());
        assert_eq!(queued[1].position, delta.last.next());
        let Change::Patch { order, changed, .. } = next(&mut anchored).await.change else { panic!() };
        assert_eq!(order, [queued[0]]);
        assert!(changed.is_empty());
    }
    live.record(Origin::Hub, taken(prompt), None).await.unwrap();
    let Change::Patch { order, changed, complete: true, .. } = next(&mut source).await.change else { panic!() };
    assert_eq!(order.len(), capacity);
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].order.id.seq, prompt);
}

#[tokio::test]
async fn a_reader_at_one_call_hears_its_group_grow() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let call = |n: i64| command(&format!("m{n}"), &format!("c{n}"), "make", None);
    hub.store().seed_events(&document().chat, &[1, 2, 3].map(|n| (n, call(n)))).unwrap();
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let (_, mut anchored) = open(&service, anchor(2), None).await;
    let Change::Replace { newest, groups, .. } = next(&mut anchored).await.change else { panic!() };
    let at = newest[0].order;
    let group = |last: u64, calls| {
        let id = |seq| ItemId { seq: Seq::new(seq), member: 0 };
        let last = Order { position: Place::new(last), id: id(last) };
        CallGroup { first: id(1), head: at, last, calls }
    };
    assert_eq!(groups, [group(3, 3)]);

    let live = hub.live_session(&document().chat).await.unwrap();
    live.record(Origin::Hub, call(4), None).await.unwrap();
    let Change::Patch { order, changed, groups, .. } = next(&mut anchored).await.change else { panic!() };
    assert_eq!((order, changed, groups), (vec![at], vec![], vec![group(4, 4)]));
}

async fn filled(source: &mut Source) -> usize {
    let Change::Replace { newest, complete, .. } = next(source).await.change else { panic!() };
    let mut count = newest.len();
    if complete {
        return count;
    }
    loop {
        let Change::Patch { order, complete, .. } = next(source).await.change else { panic!() };
        assert!(order.len() > count);
        count = order.len();
        if complete {
            return count;
        }
    }
}

#[tokio::test]
async fn a_reader_away_from_the_end_hears_status_but_skips_other_writing_and_hidden_saves() {
    use protocol::tail::{Retrying, Tail};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.store().seed_events(&document().chat, &[(1, text("first", "first"))]).unwrap();
    let run = RunId::new(1);
    let session = carried_on(&hub, &stand_in_worker(&hub), run);
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub, &client);
    let (_, mut source) = open(&service, anchor(1), None).await;
    assert!(matches!(next(&mut source).await.change, Change::Replace { .. }));

    session.send_item(Item::Tail { run, tail: writing(run, "away") }).await;
    flushed(&session).await;
    let (hidden, _) = session.record(Origin::Hub, within("child", text("child", "elsewhere")), None).await.unwrap();
    let change = tokio::time::timeout(WAIT, source()).await.unwrap().unwrap();
    assert!(matches!(change,Delivery::Progress(seq) if seq == hidden.seq.get()));

    let retrying = Retrying { run: Some(run), attempt: 2, of: None, status: None, delay_ms: None };
    session.send_item(Item::Retrying { run, retrying }).await;
    flushed(&session).await;
    let Change::Writing(Some(writing)) = next(&mut source).await.change else { panic!() };
    assert_eq!(writing.tail, Tail { retrying: Some(retrying), ..Tail::default() });
    session.send_item(Item::Tail { run, tail: Tail::default() }).await;
    flushed(&session).await;
    assert_eq!(next(&mut source).await.change, Change::Writing(None));
}
