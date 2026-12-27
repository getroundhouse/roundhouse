use std::sync::Arc;

use parking_lot::Mutex;
use protocol::capability::Control;
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{ClientDevice, DeviceId, Seq};
use protocol::prompt::Prompt;
use protocol::worker::{WorkerRequest, WorkerResponse};
use tokio::sync::oneshot;

use super::turns::Chat;
use crate::hub::computers::tests::Desk;
use crate::hub::stand_in_workers::{answering_first, answering_first_in_time};
use crate::worker_link::Answer;

/// Refuses the second prompt the first time it's sent, as Codex refuses one while its turn can't be steered, such as a
/// review.
async fn a_chat_that_refuses_a_steer(dir: &std::path::Path) -> Chat {
    let chat = Chat::idle(dir).await;
    let sent: Arc<Mutex<Vec<Seq>>> = Arc::default();
    answering_first(&chat.hub, &chat.workspace.id, &chat.asked, move |request| {
        let WorkerRequest::AgentControl(asked) = request else { return None };
        let Control::Prompt { seq, .. } = asked.control else { return None };
        let mut sent = sent.lock();
        if sent.contains(&seq) {
            return None;
        }
        sent.push(seq);
        (sent.len() == 2).then_some(Ok(WorkerResponse::AfterTheTurn))
    });
    chat
}

fn studio() -> ClientDevice {
    ClientDevice { id: "studio".into(), name: "Studio".into() }
}

fn laptop() -> ClientDevice {
    ClientDevice { id: "laptop".into(), name: "Laptop".into() }
}

fn here(chat: &Chat) -> Vec<DeviceId> {
    chat.hub.computers_offered(&chat.id).into_iter().filter(|found| found.here).map(|found| found.device.id).collect()
}

async fn working_on_the_studios_prompt(chat: &Chat) -> (Desk, Desk) {
    let desks = (Desk::allowing(&chat.hub, "studio").await, Desk::allowing(&chat.hub, "laptop").await);
    let (work, _) =
        chat.hub.session_prompt(chat.id.clone(), None, Prompt::new("work here"), Some(studio())).await.unwrap();
    assert_eq!(chat.given(1).await, [work]);
    chat.says([EventBody::PromptTaken { prompt: work }]).await;
    assert_eq!(here(chat), [studio().id]);
    desks
}

#[tokio::test]
async fn a_deferred_steer_changes_here_only_when_the_agent_takes_it() {
    let dir = tempfile::tempdir().unwrap();
    let chat = a_chat_that_refuses_a_steer(dir.path()).await;
    let _desks = working_on_the_studios_prompt(&chat).await;

    let next = Prompt::new("next");
    chat.hub.session_queue(chat.id.clone(), "q".into(), next.clone(), Some(&laptop())).await.unwrap();
    chat.hub.session_queue(chat.id.clone(), "q".into(), next, Some(&studio())).await.unwrap();
    chat.hub.session_send_queued(chat.id.clone(), "q".into()).await.unwrap();
    chat.caught_up().await;
    let next = chat.given(2).await[1];
    assert_eq!(here(&chat), [studio().id]);
    let (later, _) = chat.hub.session_prompt(chat.id.clone(), None, Prompt::new("later"), None).await.unwrap();
    chat.caught_up().await;
    chat.finishes(None, TurnOutcome::Success).await;
    assert_eq!(&chat.given(4).await[1..], [next, next, later]);

    assert_eq!(here(&chat), [studio().id]);
    chat.says([EventBody::PromptTaken { prompt: next }]).await;
    assert_eq!(here(&chat), [laptop().id]);
    chat.says([EventBody::PromptTaken { prompt: later }]).await;
    assert!(here(&chat).is_empty());
}

#[tokio::test]
async fn a_dropped_steer_from_another_computer_never_changes_here() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::idle(dir.path()).await;
    let _desks = working_on_the_studios_prompt(&chat).await;

    let (prompt, _) =
        chat.hub.session_prompt(chat.id.clone(), None, Prompt::new("next"), Some(laptop())).await.unwrap();
    assert_eq!(chat.given(2).await[1], prompt);
    assert_eq!(here(&chat), [studio().id]);
    chat.says([EventBody::PromptDropped { prompt }]).await;

    assert_eq!(here(&chat), [studio().id]);
    chat.says([EventBody::PromptTaken { prompt }]).await;
    assert_eq!(here(&chat), [studio().id], "a late report cannot undo a drop");
}

#[tokio::test]
async fn a_prompt_a_run_refuses_while_its_turn_runs_goes_again_once_the_turn_ends_and_the_next_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let chat = a_chat_that_refuses_a_steer(dir.path()).await;
    let (work, _) = chat.hub.session_prompt(chat.id.clone(), None, Prompt::new("work"), None).await.unwrap();
    assert_eq!(chat.given(1).await, [work]);
    chat.says([EventBody::PromptTaken { prompt: work }]).await;

    let (refused, _) = chat.hub.session_prompt(chat.id.clone(), None, Prompt::new("refused"), None).await.unwrap();
    let (later, _) = chat.hub.session_prompt(chat.id.clone(), None, Prompt::new("later"), None).await.unwrap();
    chat.caught_up().await;
    let meanwhile = chat.asked.prompts_given(&chat.id);
    chat.finishes(None, TurnOutcome::Success).await;
    let after = chat.given(4).await;

    assert_eq!(meanwhile, [work, refused], "refused, and the next kept to follow it");
    assert_eq!(after, [work, refused, refused, later], "both, in the order they were recorded");
    assert!(chat.log().iter().all(|e| !matches!(e.body, EventBody::PromptDropped { .. })));
}

#[tokio::test]
async fn a_stopped_turn_drops_what_waited_for_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let chat = a_chat_that_refuses_a_steer(dir.path()).await;
    let (work, _) = chat.hub.session_prompt(chat.id.clone(), None, Prompt::new("work"), None).await.unwrap();
    assert_eq!(chat.given(1).await, [work]);
    chat.says([EventBody::PromptTaken { prompt: work }]).await;
    let (next, _) = chat.hub.session_prompt(chat.id.clone(), None, Prompt::new("next"), None).await.unwrap();
    // Once the run has refused it and the hub has kept it for the turn's end, so the turn stops after that. The next
    // test has the hub take in the refusal only once the turn has ended.
    chat.caught_up().await;

    chat.finishes(None, TurnOutcome::Cancelled).await;
    chat.caught_up().await;

    assert_eq!(chat.asked.prompts_given(&chat.id), [work, next], "refused, and never sent again");
    let dropped = chat.log().iter().any(|e| matches!(e.body, EventBody::PromptDropped { prompt } if prompt == next));
    assert!(dropped, "and the log says so");
    assert!(chat.record().untaken.unwrap_or_default().is_empty(), "so nothing's left for the agent to take");
}

#[tokio::test]
async fn a_stopped_turn_drops_what_the_run_refused_though_the_hub_hears_of_the_refusal_after_the_turns_end() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::idle(dir.path()).await;
    let (refuse, refusal) = oneshot::channel();
    let refusal = Mutex::new(Some(refusal));
    let sent: Mutex<Vec<Seq>> = Mutex::default();
    answering_first_in_time(&chat.hub, &chat.workspace.id, &chat.asked, move |request| {
        let WorkerRequest::AgentControl(asked) = request else { return None };
        let Control::Prompt { seq, .. } = asked.control else { return None };
        let mut sent = sent.lock();
        sent.push(seq);
        (sent.len() == 2).then(|| Answer::Later(refusal.lock().take().expect("refused once")))
    });
    let (work, _) = chat.hub.session_prompt(chat.id.clone(), None, Prompt::new("work"), None).await.unwrap();
    assert_eq!(chat.given(1).await, [work]);
    chat.says([EventBody::PromptTaken { prompt: work }]).await;
    let (next, _) = chat.hub.session_prompt(chat.id.clone(), None, Prompt::new("next"), None).await.unwrap();
    assert_eq!(chat.given(2).await, [work, next]);

    chat.finishes(None, TurnOutcome::Cancelled).await;
    refuse.send(Ok(WorkerResponse::AfterTheTurn)).unwrap();
    chat.caught_up().await;

    assert_eq!(chat.asked.prompts_given(&chat.id), [work, next], "refused, and never sent again");
    let dropped = chat.log().iter().any(|e| matches!(e.body, EventBody::PromptDropped { prompt } if prompt == next));
    assert!(dropped, "and the log says so");
    assert!(chat.record().untaken.unwrap_or_default().is_empty(), "so nothing's left for the agent to take");
}
