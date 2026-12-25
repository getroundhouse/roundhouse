use protocol::prompt::Prompt;
use protocol::worker::WorkerResponse;
use tokio::sync::oneshot;
use waiting::task::for_signal;

use super::order::{pause, pending, running};
use crate::session::LiveSession;
use crate::store::tests::hold_reader;

async fn block_reader(live: &LiveSession, editing: bool, steers: bool) -> tokio::sync::MutexGuard<'_, ()> {
    let held = if editing { &live.queue_lock } else { &live.submitting }.lock().await;
    pending(std::pin::pin!(live.deliver_message(true)));
    if steers {
        pending(std::pin::pin!(live.deliver_message(false)));
    }
    if editing {
        waiting::task::wait("reader owns submission", || live.submitting.try_lock().is_err()).await;
    } else {
        for_signal("earlier queue read waiting", live.queued.joining.notified()).await;
    }
    held
}

#[tokio::test]
async fn a_turn_ending_behind_stop_leaves_the_queued_prompt_editable() {
    use protocol::event::{AgentRunState, EventBody, TurnOutcome};

    use crate::session::Origin;

    for editing in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, live, asked, reply) = running(dir.path()).await;
        reply.send(Ok(WorkerResponse::Ok)).unwrap();
        let (prompt, _) = hub.session_prompt(live.id.clone(), None, Prompt::new("work"), None).await.unwrap();
        live.delivered().await;
        let run = super::launching::current_run(&live);
        let origin = Origin::Run { run, current: true, numbered: None, timing: None };
        live.record(origin, EventBody::PromptTaken { prompt }, None).await.unwrap();
        let id = protocol::model::ClientMessageId::from("later");
        hub.session_queue(live.id.clone(), id.clone(), Prompt::new("next"), None).await.unwrap();
        assert!(!live.ready_for_queue());

        let gate = block_reader(&live, editing, false).await;
        let stopped = live.stops.subscribe();
        let mut stop = std::pin::pin!(hub.session_cancel(live.id.clone()));
        pending(stop.as_mut());
        assert!(stopped.has_changed().unwrap());
        live.record(origin, protocol::fixtures::turn_ended(TurnOutcome::Success), None).await.unwrap();
        live.record(origin, EventBody::AgentState { state: AgentRunState::Idle }, None).await.unwrap();
        assert!(live.ready_for_queue());
        drop(gate);
        stop.await.unwrap();
        live.delivered().await;

        let chat = hub.session_get(live.id.clone()).await.unwrap();
        assert!(chat.queue_held);
        assert_eq!(*asked.lock(), ["work", "Stop"]);
        assert_eq!(chat.queued.len(), 1);
        assert_eq!(chat.queued[0].client_msg_id, id);
        assert_eq!(hub.store().sent_at(&live.id, &id).unwrap(), None);
        let edited = hub.session_change_queued(live.id.clone(), id, "edited".into()).await.unwrap();
        assert_eq!(edited.queued[0].prompt.text, "edited");
    }
}

#[tokio::test]
async fn a_later_automatic_steer_waits_for_an_already_waiting_goal() {
    use protocol::model::{QueueDelivery, QueueIntent, QueuedPrompt};
    use protocol::prompt::PromptFrom;

    for editing in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (_hub, live, asked, reply) = running(dir.path()).await;
        reply.send(Ok(WorkerResponse::Ok)).unwrap();
        let gate = block_reader(&live, editing, true).await;
        let mut goal = std::pin::pin!(live.goal(pause()));
        pending(goal.as_mut());
        let steer = QueuedPrompt {
            client_msg_id: "later".into(),
            prompt: Prompt::new("steer"),
            from: PromptFrom::Session { session: "other".into() },
            intent: Some(QueueIntent::chat(QueueDelivery::Steer)),
            compaction: None,
        };
        let id = live.id.clone();
        let mut enqueue = std::pin::pin!(async {
            live.queue_with(move |store| store.queue_message(&id, &steer, None)).await.unwrap().1.unwrap();
        });
        if editing {
            pending(enqueue.as_mut());
            drop(gate);
            enqueue.await;
        } else {
            enqueue.await;
            drop(gate);
        }
        tokio::join!(goal, live.deliver_message(false)).0.unwrap();
        live.delivered().await;
        assert_eq!(*asked.lock(), ["Pause", "steer"], "editing = {editing}");
    }
}

#[tokio::test]
async fn news_queued_while_reading_cannot_pass_a_waiting_goal() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, live, asked, reply) = running(dir.path()).await;
    reply.send(Ok(WorkerResponse::Ok)).unwrap();
    let mut follow = protocol::fixtures::pull_request_wait("f");
    follow.told_by = protocol::model::ToldBy::Queue;
    hub.store().start_follow(&follow).unwrap();
    let mut goal = std::pin::pin!(live.goal(pause()));
    let (locked, ready) = oneshot::channel();
    let (release, gate) = oneshot::channel();
    let holding = tokio::task::spawn_blocking({
        let hub = hub.clone();
        move || {
            let _read = hold_reader(hub.store());
            locked.send(()).unwrap();
            let _ = gate.blocking_recv();
        }
    });
    ready.await.unwrap();
    live.send_the_hubs_soon();
    waiting::task::wait("reader owns both locks", || live.queue_lock.try_lock().is_err()).await;
    pending(goal.as_mut());
    // Follow news is queued by the writer in the same commit as the follow ending.
    hub.store().call_off_session_follow(&live.id, &follow.id, 2).unwrap().unwrap();
    live.send_the_hubs_soon();
    release.send(()).unwrap();
    holding.await.unwrap();
    goal.await.unwrap();
    live.delivered().await;
    let calls = asked.lock();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], "Pause", "{calls:?}");
    assert!(calls[1].contains("follow_id"));
}
