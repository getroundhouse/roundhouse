use hub_scheduling::testing::{idle, running};
use protocol::client::window::{Change, INITIAL_ITEMS, Waiting, Window};
use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures::events::{text, user_prompt};
use protocol::fixtures::{allow_once, approval_request, decided, request_failed, to_run};
use protocol::model::Seq;
use protocol::worker::sessions::WorkerEvent;

use super::watches::{anchor, document, next, open, request};
use crate::hub::tests::hub_in;
use crate::server::tests::{logs, revocable_service, the_chat};
use crate::store::tests::turn_ended;
use crate::store::{FromWorker, Report};

fn asked(waiting: &Waiting) -> Vec<Seq> {
    waiting.requests.iter().map(|item| item.order.id.seq).collect()
}

#[tokio::test]
async fn a_request_comes_with_whatever_window_is_read_until_its_answered() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let chat = the_chat(&hub).await;
    let record = async |body: EventBody| logs(&chat, body).await.seq;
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
async fn retry_goes_with_the_next_prompt_or_a_new_turn_even_without_a_log_entry() {
    for new_turn in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let store = hub.store();
        store.meets_its_worker("s");
        let failed = store.append(&document().chat, None, &request_failed("limited", None)).unwrap().event.seq;
        let mut ended = turn_ended(TurnOutcome::Error);
        let WorkerEvent::TurnEnded { end, .. } = &mut ended else { unreachable!() };
        end.request_failed = true;
        store.hears("s", ended);
        store.hears("s", WorkerEvent::ExecutionChanged(Box::new(idle())));
        let chat = the_chat(&hub).await;
        let client = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &client);
        let (_, mut source) = open(&service, Window::LATEST, None).await;
        let before = next(&mut source).await;
        assert_eq!(before.waiting.unwrap().retry, Some(failed));

        if new_turn {
            let event = store.worker_event("s", WorkerEvent::ExecutionChanged(Box::new(running())));
            chat.change(move |store, schedule| {
                let report = store.record_worker_event(schedule, &event, FromWorker::default()).unwrap();
                assert_eq!(report, Report::Recorded);
                Ok(())
            })
            .await
            .unwrap();
            let delta = next(&mut source).await;
            assert_eq!(delta.through, before.through);
            assert_eq!(delta.change, Change::Covered);
            assert_eq!(delta.waiting.unwrap().retry, None);
        } else {
            let sent = logs(&chat, user_prompt("Continue")).await;
            let delta = next(&mut source).await;
            assert_eq!(delta.waiting.unwrap().retry, None);
            let Change::Patch { changed, .. } = delta.change else { panic!("{:?}", delta.change) };
            assert_eq!(changed.last().unwrap().order.id.seq, sent.seq);
        }
    }
}
