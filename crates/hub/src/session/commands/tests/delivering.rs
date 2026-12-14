use std::sync::atomic::{AtomicBool, Ordering};

use protocol::capability::{Claimed, Control};
use protocol::client::ErrorCode;
use protocol::event::EventBody;
use protocol::model::{QueuedPrompt, Seq, SessionId};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::{AgentStarted, WorkerRequest, WorkerResponse};

use super::launching::{Asked, methods, worker};
use crate::hub::tests::{claimed, hub_with_worktree, serving, taken};
use crate::worker_link::WorkerLink;

/// Its run refused the prompt, so it says nothing more of the turn the prompt started. The queue waits for the person,
/// as after a failed turn.
#[tokio::test]
async fn a_chat_whose_prompt_its_running_agent_never_had_isnt_left_at_work() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let link = WorkerLink::answering(|request| {
        if let WorkerRequest::AgentControl(_) = request {
            return Some(Err(protocol::client::ApiError::new(ErrorCode::Worker, "the agent refused it")));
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
    let prompt = Control::Prompt {
        seq: Seq::new(1),
        prompt: protocol::prompt::Prompt::new("x"),
        extras: protocol::capability::prompts::Extras::default(),
    };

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

        live.send_the_hubs().await;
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
