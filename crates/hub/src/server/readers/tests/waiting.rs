use hub_scheduling::Timing;
use hub_scheduling::testing::{idle, run, running, submission};
use protocol::client::window::{Change, INITIAL_ITEMS, PromptState, SentPrompt, Waiting, Window};
use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures::events::{text, user_prompt};
use protocol::fixtures::{allow_once, approval_request, decided, request_failed, to_run};
use protocol::model::Seq;
use protocol::worker::executions::{Foreground, WorkerEvent};
use test_worker::ScriptedExecutions;
use waiting::task::for_signal;

use super::watches::{anchor, document, next, open, request};
use crate::hub::tests::hub_in;
use crate::server::tests::{logs, revocable_service, the_chat};
use crate::store::tests::turn_ended;
use crate::store::{FromWorker, Report, Schedule};

fn asked(waiting: &Waiting) -> Vec<Seq> {
    waiting.requests.iter().map(|item| item.order.id.seq).collect()
}

#[tokio::test]
async fn a_new_worker_connection_leaves_the_previous_handoff_uncertain_until_the_agent_answers() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let chat = the_chat(&hub).await;
    let worker = ScriptedExecutions::default();
    let id = document().chat;
    worker.publish(&id, WorkerEvent::ExecutionChanged(Box::new(running())));
    let link = worker.connect();
    let _lost = chat.connect(link.client()).await.unwrap();
    chat.prepared("p".into(), run().selection).await.unwrap();
    let logged = chat.submit(submission("p", Timing::Now)).await.unwrap().at.unwrap();
    drop(for_signal("the prompt to reach the worker", worker.commanded()).await);
    chat.reconsider().await.unwrap();
    let (_, mut source) = open(&service, Window::LATEST, None).await;
    let sent = |state| [SentPrompt { id: "p".into(), logged, state }];
    let before = next(&mut source).await;
    assert_eq!(before.waiting.unwrap().sent, sent(PromptState::Sending));

    let replacement = worker.connect();
    let _lost = chat.connect(replacement.client()).await.unwrap();
    let stale = next(&mut source).await;
    assert_eq!(stale.through, before.through);
    assert_eq!(stale.change, Change::Covered);
    assert_eq!(stale.waiting.unwrap().sent, sent(PromptState::Uncertain));

    worker.publish(&id, WorkerEvent::PromptAccepted { prompt: "p".into(), run: run().id });
    assert!(next(&mut source).await.waiting.unwrap().sent.is_empty());
}

#[tokio::test]
async fn a_handoff_can_change_without_a_new_log_entry_or_a_scheduler_for_the_reader() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let store = hub.store();
    let id = document().chat;
    let mut schedule = Schedule::new(id.clone());
    store.submit_prompt(&mut schedule, &submission("queued", Timing::Later)).unwrap();
    let first = store.submit_prompt(&mut schedule, &submission("first", Timing::Now)).unwrap().at.unwrap();
    store.hand_over(&mut schedule, &"first".into(), None).unwrap().unwrap();
    let second = store.submit_prompt(&mut schedule, &submission("second", Timing::Now)).unwrap().at.unwrap();
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let window = anchor(second.get());
    let (_, mut source) = open(&service, window, None).await;
    let sent = |state| {
        [
            SentPrompt { id: "first".into(), logged: first, state },
            SentPrompt { id: "second".into(), logged: second, state: PromptState::Pending },
        ]
    };

    let before = next(&mut source).await;
    assert_eq!(before.waiting.unwrap().sent, sent(PromptState::Uncertain));
    assert!(!hub.has_scheduler(&id));

    store.never_handed_over(&mut schedule).unwrap();
    store.chat_changed(&id, &"w".into(), &[crate::store::Fact::Work]);
    let after = next(&mut source).await;
    assert_eq!(after.through, before.through);
    assert_eq!(after.change, Change::Covered);
    assert_eq!(after.waiting.unwrap().sent, sent(PromptState::Pending));
    assert!(!hub.has_scheduler(&id));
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
            let mut execution = running();
            execution.foreground = Foreground::Running { turn: 2 };
            let event = store.worker_event("s", WorkerEvent::ExecutionChanged(Box::new(execution)));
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

#[tokio::test]
async fn an_older_app_sees_how_to_handle_a_form_while_a_current_app_can_answer_it() {
    use protocol::capability::approvals::{Asks, Decision};
    use protocol::capability::asking::{ServerAnswer, ServerRequest, ServerWants};
    use protocol::client::reader::Body;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let chat = the_chat(&hub).await;
    let form = ServerRequest {
        server: "reports".into(),
        message: "Export?".into(),
        wants: ServerWants::Form { fields: vec![] },
    };
    logs(&chat, approval_request("form", Asks::Server(form)).into()).await;
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let (_, mut source) = open(&service, Window::LATEST, None).await;
    let delta = next(&mut source).await;
    let Change::Replace { newest, .. } = delta.change else { panic!() };
    assert!(
        matches!(&newest[0].body, Body::Notice { message, .. } if message.contains("update") && message.contains("stop"))
    );
    let waiting = delta.waiting.unwrap();
    assert_eq!(waiting.requests[0].order.id, newest[0].order.id);
    assert!(matches!(waiting.requests[0].body, Body::ApprovalRequested { .. }));

    logs(&chat, decided("form", Decision::Respond(ServerAnswer::Decline))).await;
    let delta = next(&mut source).await;
    assert!(delta.waiting.unwrap().requests.is_empty());
    let Change::Patch { changed, .. } = delta.change else { panic!() };
    assert!(matches!(changed[0].body, Body::ApprovalRequested { .. }));
    assert!(changed[0].approval.is_some());
}
