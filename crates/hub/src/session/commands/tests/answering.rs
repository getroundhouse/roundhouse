use std::future::Future as _;
use std::task::{Context, Waker};

use protocol::capability::Capabilities;
use protocol::capability::approvals::Requests;
use protocol::fixtures::{allow_once, approval_request, to_run};
use protocol::model::{FollowNews, QueuedPrompt, RunId};
use protocol::prompt::{Prompt, PromptFrom};

use crate::hub::tests::{carried_on, flushed, hub_in, hub_with_worktree, taking_worker};
use crate::session::progress::Step;
use crate::session::record::Admitted;
use crate::session::{Item, Origin};

/// The store has each event before the session takes it in, so a client can read a request in the log first, and an
/// answer it sends then is taken once the session has, rather than refused as answering nothing.
#[tokio::test]
async fn an_answer_to_a_request_in_the_log_is_taken_however_soon_it_comes() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (link, asked) = taking_worker(&hub);
    let run = RunId::new(1);
    let live = carried_on(&hub, &link, run);
    let mut claims = Capabilities::default();
    claims.approvals.requests = Some(Requests { parts: Vec::new(), kept: Vec::new() });
    let init = protocol::fixtures::started_claiming(claims);
    live.send_item(Item::Event {
        run,
        body: Box::new(init),
        raw: None,
        attachments: Vec::new(),
        seq: None,
        timing: None,
    })
    .await;
    flushed(&live).await;
    let request = approval_request("a", to_run("ls")).into();

    // Recorded as the session records an event, and held between the store's commit and the session taking it in.
    let in_order = live.recording.lock().await;
    let origin = Origin::Run { run, current: true, numbered: None, timing: None };
    let Step { body, change, next, .. } = live.state.lock().progress.step(origin, request, true);
    let id = live.id.clone();
    let appended = hub.blocking(move |store| store.append(&id, Some(run), &body, None, None, Some(change))).await;
    let appended = appended.unwrap();
    let mut answering = std::pin::pin!(live.handle_decide("a".into(), allow_once()));
    let early = answering.as_mut().poll(&mut Context::from_waker(Waker::noop()));
    assert!(early.is_pending(), "it waits for what's recorded before it, rather than {early:?}");
    live.state.lock().progress.take(next, appended.event.seq, appended.event.ts_ms, appended.untaken.clone());
    drop(in_order);

    answering.await.unwrap();
    assert!(asked.lock().iter().any(|sent| sent.contains(r#""decide""#)), "and passes it on: {:?}", asked.lock());
}

/// Whether the agent can take a prompt the hub wrote is decided as it's recorded, in order with everything else, so an
/// approval recorded while the hub was reading its queue holds the prompt all the same.
#[tokio::test]
async fn the_hubs_prompt_waits_for_an_approval_recorded_while_it_was_on_its_way() {
    approval_during_delivery(true).await;
}

#[tokio::test]
async fn an_automatic_turn_waits_for_an_approval_recorded_while_it_was_on_its_way() {
    approval_during_delivery(false).await;
}

async fn approval_during_delivery(steer: bool) {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let (link, _) = taking_worker(&hub);
    let run = RunId::new(1);
    let live = carried_on(&hub, &link, run);
    let mut claims = Capabilities::default();
    claims.approvals.requests = Some(Requests { parts: Vec::new(), kept: Vec::new() });
    let init = protocol::fixtures::started_claiming(claims);
    live.send_item(Item::Event {
        run,
        body: Box::new(init),
        raw: None,
        attachments: Vec::new(),
        seq: None,
        timing: None,
    })
    .await;
    flushed(&live).await;
    let from = if steer {
        PromptFrom::Follow { follow: "f".into(), news: FollowNews::TimedOut { pull_requests: Vec::new() } }
    } else {
        assert!(live.ready_for_queue());
        PromptFrom::Person
    };
    let news = QueuedPrompt {
        intent: None,
        client_msg_id: "news".into(),
        prompt: Prompt::new("news"),
        from,
        compaction: None,
    };
    let id = live.id.clone();
    hub.blocking(move |store| store.queue_prompt(&id, &news)).await.unwrap();

    // Reading its queue, and held from before that read until the approval is recorded.
    let in_order = live.recording.lock().await;
    let mut sending =
        std::pin::pin!(async { if steer { live.send_the_hubs().await } else { live.send_queued().await } });
    assert!(sending.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
    let origin = Origin::Run { run, current: true, numbered: None, timing: None };
    let request = approval_request("a", to_run("ls")).into();
    live.record_in_order(origin, request, None, |_| Ok(Admitted::default())).await.unwrap();
    drop(in_order);
    sending.await;

    let id = live.id.clone();
    let queued = hub.blocking(move |store| store.get_session(&id)).await.unwrap().session.queued;
    assert_eq!(queued.iter().map(|queued| queued.client_msg_id.as_str()).collect::<Vec<_>>(), ["news"]);
}
