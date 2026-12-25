use std::sync::atomic::{AtomicBool, Ordering};

use protocol::capability::prompts::Extras;
use protocol::capability::{Claimed, Control};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::diagnostic::Report;
use protocol::event::{EventBody, ExitReason};
use protocol::fixtures::events::user_prompt;
use protocol::model::{QueuedPrompt, RunId, Seq, SessionId};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::{AgentStarted, Delivery, WorkerRequest, WorkerResponse};

use super::launching::{Asked, methods, worker};
use crate::hub::tests::{carried_on, claimed, flushed, hub_with_worktree, serving, taken, taking_worker};
use crate::session::{Item, Origin};
use crate::worker_link::WorkerLink;

/// Its run refused the prompt, so it says nothing more of the turn the prompt started. The queue waits for the person,
/// as after a failed turn.
#[tokio::test]
async fn a_chat_whose_prompt_its_running_agent_never_had_isnt_left_at_work() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let link = WorkerLink::answering(|request| {
        if let WorkerRequest::AgentControl(_) = request {
            return Some(Err(ApiError::new(ErrorCode::Worker, "the agent refused it")));
        }
        let WorkerRequest::AgentStart(spec) = request else { return Some(Ok(taken(&request))) };
        Some(Ok(WorkerResponse::AgentStarted(AgentStarted {
            pid: 7,
            run: spec.run,
            already_running: false,
            capabilities: Box::new(claimed()),
        })))
    });
    serving(&hub, &link);

    hub.session_prompt("s".into(), None, protocol::prompt::Prompt::new("x"), None).await.unwrap();
    // Once the prompt's delivery is done.
    hub.live_session(&"s".into()).await.unwrap().delivered().await;

    let id = SessionId::from("s");
    let session = hub.blocking(move |store| store.get_session(&id)).await.unwrap().session;
    assert_eq!((session.status, session.queue_held), (protocol::model::SessionStatus::Idle, true));
    let log = hub.blocking(|store| store.read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false)).await.unwrap();
    assert!(log.iter().any(|event| matches!(event.body, EventBody::PromptDropped { .. })), "{log:?}");
}

#[tokio::test]
async fn a_dispatch_queued_behind_worker_loss_stays_out_of_the_log() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let (link, _) = taking_worker(&hub);
    let run = RunId::new(1);
    let live = carried_on(&hub, &link, run);
    let send = |seq| Control::Prompt { seq, prompt: Prompt::new("go"), extras: Extras::default() };
    let (first, _) = live.record(Origin::Hub, user_prompt("go"), None).await.unwrap();
    assert_eq!(live.control_claimed(&link, send(first.seq), &claimed()).await.unwrap(), Delivery::Delivered);
    let (second, _) = live.record(Origin::Hub, user_prompt("go"), None).await.unwrap();
    live.state.lock().handed_through = Some(second.seq);
    link.close().await;

    // Queue the loss and dispatch on this thread before ingest gets to run.
    live.ingest.try_send(Item::AgentLost { link: link.id, reason: ExitReason::WorkerLost }).unwrap();
    let error = live.control_claimed(&link, send(second.seq), &claimed()).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Worker);
    flushed(&live).await;

    let log = hub.blocking(|store| store.read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false)).await.unwrap();
    assert!(log.iter().any(|event| event.run == Some(run) && matches!(event.body, EventBody::AgentExited { .. })));
    let dispatched = log.iter().filter_map(|event| {
        let EventBody::Diagnostic { fact } = &event.body else { return None };
        let Report::PromptDispatched { prompt_seq } = **fact else { return None };
        Some((event.run, prompt_seq))
    });
    assert_eq!(dispatched.collect::<Vec<_>>(), [(Some(run), first.seq)]);
}

#[tokio::test]
async fn worker_loss_and_failed_delivery_drop_only_the_handed_prompt_once() {
    for loss_first in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        let (link, _) = taking_worker(&hub);
        let live = carried_on(&hub, &link, RunId::new(1));
        let (handed, _) = live.record(Origin::Hub, user_prompt("on its way"), None).await.unwrap();
        let (waiting, _) = live.record(Origin::Hub, user_prompt("next"), None).await.unwrap();
        live.state.lock().handed_through = Some(handed.seq);

        // Both reach the recording lock with the same prompt still untaken. Tokio grants it in request order.
        let recording = live.recording.lock().await;
        let lost = live.agent_lost(link.id, ExitReason::WorkerLost);
        let failed = live.not_delivered(handed.seq, ApiError::new(ErrorCode::Worker, "worker gone"));
        let release = async { drop(recording) };
        let recorded = if loss_first {
            tokio::join!(biased; lost, failed, release).0
        } else {
            tokio::join!(biased; failed, lost, release).1
        };

        assert!(recorded);
        let log = hub.blocking(|store| store.read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false)).await.unwrap();
        let dropped = log.iter().filter_map(|event| {
            let EventBody::PromptDropped { prompt } = event.body else { return None };
            Some(prompt)
        });
        assert_eq!(dropped.collect::<Vec<_>>(), [handed.seq], "loss first: {loss_first}");
        assert_eq!(live.state.lock().progress.queue.untaken(), [waiting.seq]);
    }
}

/// The hub hasn't heard the agent go, as when what it wrote last is still on its way. Its worker says it isn't running,
/// and the hub starts another.
#[tokio::test]
async fn a_prompt_an_agent_that_has_gone_wasnt_given_goes_to_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let (kept, gone) = (Asked::default(), AtomicBool::new(false));
    let link = WorkerLink::answering({
        let kept = kept.clone();
        move |request| {
            kept.lock().push(serde_json::to_value(&request).unwrap());
            if matches!(request, WorkerRequest::AgentControl(_)) && !gone.swap(true, Ordering::SeqCst) {
                return Some(Ok(WorkerResponse::AgentNotRunning));
            }
            let WorkerRequest::AgentStart(spec) = request else { return Some(Ok(taken(&request))) };
            Some(Ok(WorkerResponse::AgentStarted(AgentStarted {
                pid: 7,
                run: spec.run,
                already_running: false,
                capabilities: Box::new(claimed()),
            })))
        }
    });
    serving(&hub, &link);
    let live = hub.live_session(&"s".into()).await.unwrap();
    let prompt =
        Control::Prompt { seq: Seq::new(1), prompt: protocol::prompt::Prompt::new("x"), extras: Extras::default() };

    live.send_to_agent(|_| prompt.clone()).await.unwrap();

    assert_eq!(methods(&kept), ["agent_start", "agent_control", "agent_start", "agent_control"]);
    let runs: Vec<_> = kept.lock().iter().filter(|r| r["method"] == "agent_start").map(|r| r["run"].clone()).collect();
    assert_ne!(runs[0], runs[1], "each delivery starts a new run");
}

/// A run that can't be told who sent it gets it all the same. Either way the chat keeps only what was written, and is
/// named after it, as after the person's.
#[tokio::test]
async fn another_chats_prompt_comes_with_a_line_saying_which_chat_sent_it_if_its_run_can_be_told() {
    let from = PromptFrom::Session { session: "s-split".into() };
    let mut told = claimed();
    told.prompts.hidden_context = Some(Claimed {});
    for (claims, line) in [(told, from.hidden_context()), (claimed(), None)] {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        let (_link, asked) = worker(&hub, None, claims);
        let prompt = Prompt::new("Move the JSON parser");
        let brief =
            QueuedPrompt { intent: None, client_msg_id: "brief".into(), prompt, from: from.clone(), compaction: None };
        hub.blocking(move |store| store.queue_prompt(&"s".into(), &brief)).await.unwrap();
        let live = hub.live_session(&"s".into()).await.unwrap();

        live.deliver_message(false).await;
        live.delivered().await;

        let sent = asked.lock().iter().find(|request| request["method"] == "agent_control").unwrap().clone();
        assert_eq!(sent["prompt"]["text"], "Move the JSON parser");
        assert_eq!(sent["extras"]["context"].as_str(), line.as_deref());
        let log = hub.blocking(|store| store.read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false)).await.unwrap();
        let kept = log.into_iter().find_map(|event| {
            let EventBody::UserPrompt { prompt, from, .. } = event.body else { return None };
            Some((prompt.text, from))
        });
        assert_eq!(kept, Some(("Move the JSON parser".to_string(), from.clone())));
        let session = hub.blocking(|store| store.get_session(&"s".into())).await.unwrap().session;
        assert_eq!(session.title.as_deref(), Some("Move the JSON parser"));
    }
}
