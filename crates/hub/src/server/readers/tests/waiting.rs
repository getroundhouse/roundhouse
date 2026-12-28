use protocol::client::window::{Change, INITIAL_ITEMS, Waiting, Window};
use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures::events::{text, user_prompt};
use protocol::fixtures::{allow_once, approval_request, decided, request_failed, to_run, turn_ended};
use protocol::model::Seq;

use super::watches::{anchor, document, next, open, request};
use crate::hub::tests::hub_in;
use crate::server::tests::revocable_service;
use crate::session::Origin;

fn asked(waiting: &Waiting) -> Vec<Seq> {
    waiting.requests.iter().map(|item| item.order.id.seq).collect()
}

#[tokio::test]
async fn a_request_comes_with_whatever_window_is_read_until_its_answered() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = hub.live_session(&document().chat).await.unwrap();
    let record = async |body: EventBody| live.record(Origin::Hub, body, None).await.unwrap().0.seq;
    let request_of = |id: &str| approval_request(id, to_run("ls")).into();
    let first = record(request_of("a")).await;
    let second = record(request_of("b")).await;
    for n in 0..INITIAL_ITEMS {
        record(text(&format!("m{n}"), "since")).await;
    }
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);

    let (opening, mut source) = open(&service, Window::LATEST, None).await;
    let mut delta = next(&mut source).await;
    assert_eq!(asked(&delta.waiting.take().unwrap()), [first, second]);
    let newest = loop {
        if let Change::Replace { complete: true, newest: items, .. }
        | Change::Patch { complete: true, changed: items, .. } = &delta.change
        {
            break items.last().unwrap().order.id.seq;
        }
        delta = next(&mut source).await;
        assert_eq!(delta.waiting, None, "the rest of the rows don't say it again");
    };
    assert!(newest > second);

    request(&service, opening.reader, anchor(newest.get()), 1).await.unwrap();
    let moved = next(&mut source).await;
    assert_eq!(asked(&moved.waiting.unwrap()), [first, second], "the app can have missed the last");

    record(decided("a", allow_once())).await;
    let answered = next(&mut source).await;
    assert_eq!(answered.change, Change::Covered, "no row in the window changed");
    assert_eq!(asked(&answered.waiting.unwrap()), [second]);
}

#[tokio::test]
async fn retry_goes_with_the_prompt_that_uses_it_up() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = hub.live_session(&document().chat).await.unwrap();
    let record = async |body: EventBody| live.record(Origin::Hub, body, None).await.unwrap().0.seq;
    record(user_prompt("Fix it")).await;
    let failed = record(request_failed("limited", None)).await;
    let mut ended = turn_ended(TurnOutcome::Error);
    let EventBody::TurnEnded { request_failed, .. } = &mut ended else { unreachable!() };
    *request_failed = true;
    record(ended).await;
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let (_, mut source) = open(&service, Window::LATEST, None).await;
    assert_eq!(next(&mut source).await.waiting.unwrap().retry, Some(failed));

    let sent = record(user_prompt("Continue")).await;

    let delta = next(&mut source).await;
    assert_eq!(delta.waiting.unwrap().retry, None);
    let Change::Patch { changed, .. } = delta.change else { panic!("{:?}", delta.change) };
    assert_eq!(changed.last().unwrap().order.id.seq, sent);
}
