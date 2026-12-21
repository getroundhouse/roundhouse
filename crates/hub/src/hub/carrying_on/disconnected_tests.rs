use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use protocol::client::ErrorCode;
use providers::WorkerLiveness;
use tokio::time::Instant;

use super::disconnected_workspaces::Cause;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{a_chat, hub_with_stand_in_workers};
use crate::hub::tests::hub_in;
use crate::worker_link::dial_unless_gone;

async fn looking_for(hub: &Arc<Hub>, workspace: &protocol::model::Workspace, for_how_long: Duration) {
    let provider = hub.provider(&workspace.provider).unwrap();
    let (within, until) = (Duration::from_secs(5), Instant::now() + for_how_long);
    while Instant::now() < until {
        let dialed = dial_unless_gone(hub, provider.as_ref(), &workspace.instance_id, within).await;
        assert!(matches!(dialed, Ok(None)), "nothing dialed, and nothing said it was gone");
    }
}

#[tokio::test]
async fn a_worker_stays_disconnected_for_the_stopping_hub_after_the_wait_ends() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let workspace = hub.workspace(&"w".into()).await.unwrap();
    hub.disconnected.mark(&workspace.id, &workspace.instance_id, Cause::LeftByEarlierHub, true, None);

    hub.shutting_down.store(true, Ordering::SeqCst);
    hub.clone().wait_for_worker(workspace.id.clone()).await;

    assert!(hub.is_disconnected(&workspace.id));
}

#[tokio::test(start_paused = true)]
async fn a_provider_is_asked_less_often_the_longer_a_worker_has_been_disconnected_however_often_the_wait_looks() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, _) = a_chat(&hub).await;
    hub.disconnected.mark(&workspace.id, &workspace.instance_id, Cause::ConnectionDropped, false, None);
    asked.say_workers_are(WorkerLiveness::Running);

    looking_for(&hub, &workspace, Duration::from_hours(1)).await;

    let asks = asked.state_asks();
    assert!((100..=200).contains(&asks), "{asks} asks in an hour");
}

#[tokio::test(start_paused = true)]
async fn a_provider_that_cant_say_is_asked_once_however_often_the_wait_looks() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, _) = a_chat(&hub).await;
    hub.disconnected.mark(&workspace.id, &workspace.instance_id, Cause::ConnectionDropped, false, None);

    looking_for(&hub, &workspace, Duration::from_mins(10)).await;

    assert_eq!(asked.state_asks(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_request_for_a_worker_waits_for_its_provider_to_say_whether_it_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (workspace, _) = a_chat(&hub).await;
    hub.workers.lock().remove(&workspace.id);
    hub.disconnected.mark(&workspace.id, &workspace.instance_id, Cause::ConnectionDropped, false, None);
    let asking = tokio::spawn({
        let (hub, id) = (hub.clone(), workspace.id.clone());
        async move { hub.ensure_worker(&id).await.map(drop) }
    });

    waiting::task::for_what_mustnt_happen(Duration::from_secs(2)).await;
    assert!(!asking.is_finished(), "refused before its provider had been asked");
    // Found gone, and recovered.
    hub.disconnected.clear(&workspace.id);
    let started = asking.await.unwrap();

    // Once cleared, the request proceeds to start a fresh worker cleanly rather than being refused as waited for.
    started.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_request_for_a_worker_that_isnt_said_to_be_gone_is_refused_once_that_is_known_or_isnt_in_time() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (workspace, _) = a_chat(&hub).await;
    hub.workers.lock().remove(&workspace.id);
    hub.disconnected.mark(&workspace.id, &workspace.instance_id, Cause::ConnectionDropped, false, None);
    let ask = || {
        let (hub, id) = (hub.clone(), workspace.id.clone());
        tokio::spawn(async move { hub.ensure_worker(&id).await.map(drop) })
    };

    let said = ask();
    waiting::task::for_what_mustnt_happen(Duration::from_secs(1)).await;
    hub.disconnected.asked(&workspace.instance_id, crate::hub::Asked::Said);
    let refused = said.await.unwrap().unwrap_err().code;
    // A new workspace's, never asked, is given up on after what a starting hub gives a provider.
    let unasked = ask().await.unwrap().unwrap_err().code;

    assert_eq!((refused, unasked), (ErrorCode::Unavailable, ErrorCode::Unavailable));
}

#[tokio::test(start_paused = true)]
async fn a_request_waiting_for_its_turn_as_the_connection_drops_is_refused_when_it_gets_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (workspace, _) = a_chat(&hub).await;
    hub.workers.lock().remove(&workspace.id);
    let gate = hub.worker_gate(&workspace.id);
    let held = gate.lock().await;
    let asking = tokio::spawn({
        let (hub, id) = (hub.clone(), workspace.id.clone());
        async move { hub.ensure_worker(&id).await.map(drop) }
    });
    waiting::task::for_what_mustnt_happen(Duration::from_secs(1)).await;

    hub.disconnected.mark(&workspace.id, &workspace.instance_id, Cause::ConnectionDropped, true, None);
    drop(held);

    let refused = asking.await.unwrap().unwrap_err();
    assert!(refused.message.contains("waited for"), "it tried to start a worker: {}", refused.message);
}

#[tokio::test]
async fn the_workspace_is_marked_disconnected_while_the_link_still_looks_open() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (workspace, _) = a_chat(&hub).await;
    let link = hub.workers.lock().get(&workspace.id).cloned().unwrap();
    let replaced = crate::worker_link::WorkerLink::unconnected();

    let ending = hub.begin_disconnect(&workspace.id, &link, &workspace.instance_id);
    let again = hub.begin_disconnect(&workspace.id, &link, &workspace.instance_id);
    let other = hub.begin_disconnect(&workspace.id, &replaced, &workspace.instance_id);

    assert!(link.is_open(), "nothing has failed its calls yet");
    assert!(hub.disconnected.contains(&workspace.id));
    assert_eq!((ending, again, other), (Some(true), Some(false), None));
}

/// A restart leaves the prompt of a start sent to its chat's agent and not taken, with that chat at work. Its worker
/// hasn't dialed as the hub starts, so it's waited for, and is found gone only once the hub serves, which drops the
/// prompt. The chat that asked for the start is told at once, as of any end, with nothing else sending its queue.
#[tokio::test]
async fn a_starts_prompt_dropped_once_the_hub_serves_is_told_to_the_asking_chat_at_once() {
    use github::{Script, StandIn};
    use protocol::model::FollowOf;
    use protocol::prompt::PromptFrom;
    use protocol::worker::StartWorkspace;

    use crate::hub::stand_in_workers::{TIMEOUT, hub_with_stand_in_workers_reading};

    let dir = tempfile::tempdir().unwrap();
    let serving = StandIn::with(Script::default()).await;
    let (hub, asked) = hub_with_stand_in_workers_reading(dir.path(), &serving.api(), false, |_| None);
    let (_, chat) = a_chat(&hub).await;
    let asking = StartWorkspace {
        follow_chat: false,
        prompt: "Make the build faster".into(),
        attachments: Vec::new(),
        project_id: None,
        repository: None,
        agent: None,
        model: None,
        effort: None,
        mode: None,
        base_ref: None,
        provider: None,
        call: None,
        key: "k".into(),
    };
    let follow = hub.start_workspace(&chat.workspace_id, chat.id.clone(), asking, None).await.unwrap().follow;
    let FollowOf::Start { workspace: lisbon } = follow.of.clone() else { panic!("a start's follow") };
    let given = || {
        let started = hub.store.list_sessions(&lisbon).unwrap_or_default();
        let given = started.first().filter(|started| !asked.prompts_given(&started.id).is_empty());
        given.map(|started| started.id.clone()).ok_or("its chat's agent hasn't been given the prompt")
    };
    let started = waiting::task::until_ok(TIMEOUT, given).await;
    hub.observations_written().await;
    drop(hub);

    let (hub, asked) = hub_with_stand_in_workers_reading(dir.path(), &serving.api(), true, |_| None);
    asked.say_workers_are(WorkerLiveness::Gone);
    let instance = hub.workspace(&lisbon).await.unwrap().instance_id;
    hub.disconnected.mark(&lisbon, &instance, Cause::LeftByEarlierHub, true, None);
    hub.clone().wait_for_worker(lisbon.clone()).await;
    let told = || !asked.prompts_given(&chat.id).is_empty();
    waiting::task::until(TIMEOUT, "the asking chat's agent to be told", told).await;

    let log = hub.store.read_events(&chat.id, protocol::model::Seq::FIRST, 100, u64::MAX, false).unwrap();
    let said: Vec<String> = log
        .into_iter()
        .filter_map(|event| {
            let protocol::event::EventBody::UserPrompt { prompt, from: PromptFrom::Follow { .. }, .. } = event.body
            else {
                return None;
            };
            Some(prompt.text)
        })
        .collect();
    let dropped = format!(
        "The agent of roundhouse://chat/{started} in roundhouse://workspace/{lisbon} couldn't take your prompt, which \
         ended follow {}.",
        follow.id
    );
    assert_eq!(said, [dropped]);
}
