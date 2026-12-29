//! A chat can still have a prompt on its way when the worker starts shutting down.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use hub_scheduling::testing::{idle, submission};
use protocol::client::chat_view::{PromptState, PromptView};
use protocol::model::RunId;
use protocol::worker::sessions::WorkerEvent;
use test_worker::SessionCommand;
use waiting::task::for_signal;

use super::final_events_tests::{Chat, NEVER, agent_goes, exits, recorded, runs_an_agent, says, started, working};
use super::stand_in::Sevens;
use super::stopping_tests::stopping;
use crate::scheduling::{Disposition, Lost, Timing};

#[tokio::test]
async fn a_worker_can_finish_reporting_after_refusing_a_prompt_during_shutdown() {
    for refused_first in [true, false] {
        let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
        let (started, link) = started(dir.path(), &sevens, NEVER).await;
        let chat = Chat::on(&link).await;
        says(&sevens, working());
        recorded(&sevens).await;
        let (arrived, reply) = sevens.services.sessions().hold_delivery();
        chat.hub.submit(submission("queued", Timing::Later)).await.unwrap();
        says(&sevens, WorkerEvent::ExecutionChanged(Box::new(idle())));
        for_signal("the prompt to reach the worker", arrived).await.unwrap();
        let (ending, close) = sevens.before_closing.next();

        // Hold reconnection until shutdown takes the link. The test receives the loss in place of the reconnect task.
        let gate = started.hub.worker_gate(&started.workspace.id);
        let held = gate.lock().await;
        let stop = (!refused_first).then(|| stopping(&started.hub));
        if stop.is_some() {
            waiting::task::wait("the worker to receive shutdown", || !sevens.asked_to_stop().is_empty()).await;
        }
        reply.send(Err(rrpc::Error::Unavailable)).unwrap();
        let lost = for_signal("the hub to request a new link", chat.lost).await.unwrap();
        assert_eq!(lost, Lost::Command(rrpc::Error::Unavailable));
        let stop = stop.unwrap_or_else(|| stopping(&started.hub));
        for_signal("the worker to finish replying", ending).await.unwrap();
        assert_eq!(link.connected(), Err(rrpc::Error::Disconnected));
        drop(held);
        agent_goes(&sevens);
        recorded(&sevens).await;

        let store = &started.hub.store;
        assert_eq!((exits(store), runs_an_agent(store)), (1, false));
        assert_eq!(store.saved_session(&"s".into()).unwrap().handoff, Some("queued".into()));
        close.send(()).unwrap();
        for_signal("the hub to stop", stop).await.unwrap();
    }
}

#[tokio::test]
async fn shutdown_records_the_prompt_admitted_before_its_reply_and_leaves_the_next_queued() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let (started, link) = started(dir.path(), &sevens, NEVER).await;
    let chat = Chat::on(&link).await;
    chat.hub.submit(submission("first", Timing::Now)).await.unwrap();
    let receipt = for_signal("the worker to admit the prompt", sevens.services.sessions().commanded()).await;
    says(&sevens, working());
    recorded(&sevens).await;
    chat.hub.submit(submission("queued", Timing::Later)).await.unwrap();
    let (ending, close) = sevens.before_closing.next();

    let stop = stopping(&started.hub);
    waiting::task::wait("the worker to receive shutdown", || !sevens.asked_to_stop().is_empty()).await;
    says(&sevens, WorkerEvent::PromptAccepted { prompt: "first".into(), run: RunId::new(1), turn: None });
    recorded(&sevens).await;
    drop(receipt);
    for_signal("the worker to finish replying", ending).await.unwrap();
    let selection =
        *started.hub.store.scheduled_prompt(&"s".into(), &"queued".into()).unwrap().prompt.selection.unwrap();
    chat.hub.prepared("queued".into(), selection).await.unwrap();
    says(&sevens, WorkerEvent::ExecutionChanged(Box::new(idle())));
    recorded(&sevens).await;
    chat.hub.reconsider().await.unwrap();

    let store = &started.hub.store;
    assert_eq!(store.scheduled_prompt(&"s".into(), &"first".into()).unwrap().disposition, Disposition::Delivered);
    let saved = store.saved_session(&"s".into()).unwrap();
    assert_eq!(saved.handoff, None);
    assert_eq!(saved.queue[0].disposition, Disposition::Queued);
    close.send(()).unwrap();
    for_signal("the hub to stop", stop).await.unwrap();
}

#[tokio::test]
async fn a_chat_doesnt_close_a_worker_that_refuses_a_prompt_as_its_workspace_stops_it() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let (started, link) = started(dir.path(), &sevens, NEVER).await;
    let (hub, workspace) = (started.hub.clone(), started.workspace.clone());
    link.attach(&"s".into()).await;
    let chat = hub.scheduled_session(&"s".into()).await.unwrap();
    let (arrived, reply) = sevens.services.sessions().hold_delivery();
    chat.submit(submission("first", Timing::Now)).await.unwrap();
    for_signal("the prompt to reach the worker", arrived).await.unwrap();
    says(&sevens, working());
    recorded(&sevens).await;
    let (ending, close) = sevens.before_closing.next();

    let stop = tokio::spawn(async move {
        let provider = hub.provider(&workspace.provider).unwrap();
        hub.close_worker(&workspace, provider.as_ref()).await;
    });
    waiting::task::wait("the worker to receive shutdown", || !sevens.asked_to_stop().is_empty()).await;
    reply.send(Err(rrpc::Error::Unavailable)).unwrap();
    for_signal("the worker to finish replying", ending).await.unwrap();
    let mut view = chat.view();
    let uncertain = view
        .wait_for(|view| matches!(view.prompts.as_slice(), [PromptView::Sent { state: PromptState::Uncertain, .. }]));
    drop(for_signal("the chat to hear the refusal", uncertain).await.unwrap());
    assert!(link.connected().is_ok());
    agent_goes(&sevens);
    recorded(&sevens).await;

    let store = &started.hub.store;
    assert_eq!((exits(store), runs_an_agent(store)), (1, false));
    assert_eq!(store.saved_session(&"s".into()).unwrap().handoff, Some("first".into()));
    close.send(()).unwrap();
    for_signal("the provider to end the worker", stop).await.unwrap();
    assert_eq!(sevens.counts(), (1, 2));
}

#[tokio::test]
async fn a_ready_prompt_stays_queued_even_before_the_chat_can_hear_that_its_link_is_ending() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Ends {
        Hub,
        Worker,
        BeforeAttach,
        Disconnected,
    }
    use Ends::{BeforeAttach, Disconnected, Hub, Worker};
    for how in [Disconnected, Worker, BeforeAttach, Hub] {
        let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
        let (started, link) = started(dir.path(), &sevens, NEVER).await;
        if how == BeforeAttach {
            link.state().end();
        }
        let chat = Chat::on(&link).await;
        recorded(&sevens).await;
        let mut view = chat.hub.view();
        if how != BeforeAttach {
            drop(for_signal("the chat to catch up", view.wait_for(|view| !view.stale)).await.unwrap());
        }
        let mut prompt = submission("queued", Timing::Later);
        let selection = idle().run.unwrap().selection;
        prompt.prompt.selection = Some(Box::new(selection.clone()));
        chat.hub.prepared(prompt.id.clone(), selection).await.unwrap();

        // The chat decides immediately after this change, before polling for another.
        let (hub, worker) = (started.hub.clone(), link.clone());
        let leaving = chat
            .hub
            .change(move |store, chat| {
                store.submit_prompt(chat, &prompt)?;
                if how == Hub {
                    hub.shutting_down.store(true, Ordering::SeqCst);
                    return Ok(Some(hub.worker_v7.refuse()));
                }
                if how == Worker {
                    worker.state().end();
                } else if how == Disconnected {
                    worker.close();
                }
                Ok(None)
            })
            .await
            .unwrap();
        chat.hub.reconsider().await.unwrap();

        let saved = started.hub.store.saved_session(&"s".into()).unwrap();
        assert_eq!(saved.handoff, None, "{how:?}");
        assert_eq!(saved.queue[0].disposition, Disposition::Queued, "{how:?}");
        assert_eq!(link.connected().is_err(), matches!(how, Hub | Disconnected));
        assert_eq!(link.connection().upgrade().unwrap().is_stopped(), how == Disconnected);
        drop(leaving);
        link.close();
        started.close().await;
    }
}

#[tokio::test]
async fn a_refusal_while_the_worker_is_running_still_requests_a_new_dial() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let (started, link) = started(dir.path(), &sevens, NEVER).await;
    link.attach(&"s".into()).await;
    let chat = started.hub.scheduled_session(&"s".into()).await.unwrap();
    let sessions = sevens.services.sessions();
    let (arrived, reply) = sessions.hold_delivery();
    chat.submit(submission("first", Timing::Now)).await.unwrap();
    for_signal("the prompt to reach the worker", arrived).await.unwrap();
    reply.send(Err(rrpc::Error::Unavailable)).unwrap();

    for_signal("the hub to close the link", link.closed()).await;
    assert_eq!(started.hub.store.saved_session(&"s".into()).unwrap().handoff, Some("first".into()));
    sevens.worker().dial().await;

    let sent = for_signal("a new attempt after the worker reported what it had", sessions.commanded()).await;
    assert!(matches!(sent.command, SessionCommand::Deliver(prompt) if prompt.id.as_str() == "first"));
    assert_eq!(sevens.counts(), (1, 1));
    started.close().await;
}
