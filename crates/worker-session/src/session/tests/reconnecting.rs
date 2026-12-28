#![cfg(test)]
//! What each new connection is told of the commands the ones before it sent.

use std::sync::Arc;

use agents::testing::Stubborn;
use agents::{AgentError, AgentProcess};
use protocol::model::SessionId;
use protocol::worker::sessions::{LaunchRequest, StopRequest};
use rrpc::Error;
use serde_json::json;
use test_worker::SessionsLink;
use tokio::sync::{Notify, mpsc};
use waiting::Gate;

use super::harness::{accepted, advance, selection, started, steered};
use super::serving::Hub;
use super::shared_connection::{Chat, delivery};
use crate::session::commands::{EXIT_WAIT, STOP_WAIT};
use crate::session::testing::Launches;
use crate::session::{Launch, ServedSession};

#[tokio::test]
async fn a_replaced_connection_cant_admit_a_delivery_even_if_its_handler_already_started() {
    let chat = Arc::new(Chat::new("s", &json!([])));
    let next = Arc::clone(&chat);
    let (connected, mut connections) = mpsc::unbounded_channel();
    let old = SessionsLink::to(chat.session.connect(Launches(move |request: LaunchRequest| {
        // The old handler has read the request and is about to give it to the session.
        connected.send(next.connect().1).unwrap();
        Launch::new(request.opening.run, selection(), |_, _| unreachable!())
    })));

    assert_eq!(chat.offer(&old.client(), "a", 1).await, Err(Error::Disconnected));
    let link = Arc::new(SessionsLink::to(connections.try_recv().unwrap()));
    let mut hub = Hub::open(&link, &chat.id, None).await;
    assert_eq!(hub.catch_up_in_words().await, ["idle, ready", "nothing outstanding"]);
}

#[tokio::test]
async fn a_launch_and_the_stop_behind_it_are_outstanding_to_every_connection_until_each_has_its_result() {
    let id = SessionId::from("s");
    let session = ServedSession::open(id.clone());
    let launching = Gate::closed();
    let gate = launching.clone();
    let launch = move |request: LaunchRequest| {
        let gate = gate.clone();
        Launch::new(request.opening.run, selection(), move |_, _| {
            Box::pin(async move {
                gate.opened().await;
                Err(AgentError::NoAnswer)
            })
        })
    };
    let connect = || Arc::new(SessionsLink::to(session.connect(Launches(launch.clone()))));
    let link = connect();
    let mut hub = Hub::open(&link, &id, None).await;
    hub.catch_up().await;
    link.client().deliver(id.clone(), delivery("a", 1)).await.unwrap();
    hub.until("starting, run 1 launching").await;
    let link = connect();
    hub = Hub::open(&link, &id, Some(hub.cursor())).await;
    assert_eq!(hub.catch_up_in_words().await, ["a outstanding"]);
    link.client().stop(id.clone(), StopRequest::Work).await.unwrap();

    for unread in [0, 3] {
        for _ in 0..unread {
            drop(Hub::open(&connect(), &id, Some(hub.cursor())).await);
        }
        hub = Hub::open(&connect(), &id, Some(hub.cursor())).await;
        assert_eq!(hub.catch_up_in_words().await, ["a and a stop outstanding"]);
    }

    launching.open();
    assert_eq!(hub.until("stopped").await, ["a failed to launch", "idle, ready", "stopped"]);
    let link = connect();
    let mut hub = Hub::open(&link, &id, Some(hub.cursor())).await;
    assert_eq!(hub.catch_up_in_words().await, ["nothing outstanding"]);
    assert!(Hub::open(&link, &id, Some(hub.cursor())).await.caught_up());
}

#[tokio::test]
async fn a_stop_is_outstanding_until_it_has_failed_and_so_is_the_one_after_it() {
    let session = ServedSession::open("s".into());
    let told = Arc::new(Notify::new());
    let connect = || {
        let told = Arc::clone(&told);
        Arc::new(SessionsLink::to(session.connect(Launches(move |request: LaunchRequest| {
            let told = Arc::clone(&told);
            Launch::new(request.opening.run, selection(), move |output, _| {
                Box::pin(async move { Ok(Arc::new(Stubborn::new(output, told)) as Arc<dyn AgentProcess>) })
            })
        }))))
    };
    let (id, mut link) = (SessionId::from("s"), connect());
    let mut hub = Hub::open(&link, &id, None).await;
    hub.catch_up().await;
    link.client().deliver(id.clone(), delivery("a", 1)).await.unwrap();
    hub.until("a rejected: the prompt's files couldn't be read").await;

    for (result, fails) in [("stop failed", true), ("stopped", false)] {
        link.client().stop(id.clone(), StopRequest::Work).await.unwrap();
        waiting::task::for_signal("the agent to be told to exit", told.notified()).await;
        if fails {
            link = connect();
            hub = Hub::open(&link, &id, Some(hub.cursor())).await;
            assert_eq!(hub.catch_up_in_words().await, ["terminating, run 1", "a stop outstanding"]);
            advance(STOP_WAIT).await;
        }
        let read = hub.until(result).await;
        if fails {
            assert_eq!(read, ["idle, run 1", "stop failed"]);
        } else {
            assert_eq!(read, ["terminating, run 1", "run 1 exited as asked", "idle, ready", "stopped"]);
        }
        link = connect();
        hub = Hub::open(&link, &id, Some(hub.cursor())).await;
        assert_eq!(hub.catch_up_in_words().await, ["nothing outstanding"]);
    }
}

#[tokio::test]
async fn a_prompt_its_agent_never_answered_is_outstanding_until_the_agent_has_exited() {
    let chat = Chat::new("s", &json!([{"on":"turn/start","actions":["account-ready", "hold-while silent", "exit"]}]));
    let silent = chat.room.path().join("silent");
    std::fs::write(&silent, "").unwrap();
    let connect = || Arc::new(SessionsLink::to(chat.connect().1));
    let link = connect();
    let mut hub = Hub::open(&link, &chat.id, None).await;
    hub.catch_up().await;
    chat.deliver(&link.client(), "a", 1).await;
    hub.until("run 1 opened").await;
    waiting::task::wait("the prompt to be taken", || chat.has("account-ready")).await;

    hub = Hub::open(&connect(), &chat.id, Some(hub.cursor())).await;
    assert_eq!(hub.catch_up_in_words().await, ["a outstanding"]);
    // As long as the adapter waits for an answer.
    advance(agents::REPLY_WAIT).await;
    hub = Hub::open(&connect(), &chat.id, Some(hub.cursor())).await;
    assert_eq!(hub.catch_up_in_words().await, ["a outstanding"]);

    std::fs::remove_file(&silent).unwrap();
    let read = hub.until("idle, ready").await;
    assert_eq!(read[read.len() - 3..], ["run 1 exited", "a unconfirmed", "idle, ready"]);
    let mut hub = Hub::open(&connect(), &chat.id, Some(hub.cursor())).await;
    assert_eq!(hub.catch_up_in_words().await, ["nothing outstanding"]);
}

#[tokio::test]
async fn a_prompt_accepted_already_is_neither_given_nor_outstanding_when_its_sent_again() {
    let chat = Chat::new(
        "s",
        &json!([
            {"on":"turn/start","actions":[accepted("one"), started("one")]},
            {"on":"turn/steer","actions":[steered("one")]},
        ]),
    );
    let link = Arc::new(SessionsLink::to(chat.connect().1));
    let mut hub = Hub::open(&link, &chat.id, None).await;
    hub.catch_up().await;
    chat.deliver(&link.client(), "b", 1).await;
    hub.until("b accepted in one").await;

    chat.deliver(&link.client(), "b", 2).await;

    let link = Arc::new(SessionsLink::to(chat.connect().1));
    // Looking takes nothing from the reader that follows.
    assert_eq!(chat.kept(&link.client()).await, [""; 0]);
    let mut hub = Hub::open(&link, &chat.id, Some(hub.cursor())).await;
    assert_eq!(hub.catch_up_in_words().await, ["nothing outstanding"]);

    // An older queued prompt can still follow it.
    chat.deliver(&link.client(), "a", 3).await;
    assert_eq!(hub.until("a accepted in one").await, ["a accepted in one"]);
}

#[tokio::test]
async fn losing_output_doesnt_prove_exit_and_a_later_stop_can_still_end_the_run() {
    use agents::{Activity, AgentForeground, AgentOutput, ExecutionReport};

    let id = SessionId::from("s");
    let session = ServedSession::open(id.clone());
    let told = Arc::new(Notify::new());
    let first = told.clone();
    let (started, mut running) = mpsc::unbounded_channel();
    let link = Arc::new(SessionsLink::to(session.connect(Launches(move |request: LaunchRequest| {
        let (told, started) = (first.clone(), started.clone());
        Launch::new(request.opening.run, selection(), move |output, _| {
            Box::pin(async move {
                started.send(output.clone()).unwrap();
                Ok(Arc::new(Stubborn::new(output, told)) as Arc<dyn AgentProcess>)
            })
        })
    }))));
    let mut hub = Hub::open(&link, &id, None).await;
    link.client().deliver(id.clone(), delivery("a", 1)).await.unwrap();
    hub.until("a rejected: the prompt's files couldn't be read").await;
    let output = running.recv().await.unwrap();
    let activity = Activity::Running(Some("t".repeat(9 << 20).as_str().into()));
    let foreground = AgentForeground { activity, takes_input: true, selection: selection() };
    output.send(AgentOutput::Execution(ExecutionReport::Foreground(foreground))).await.unwrap();
    waiting::task::for_signal("the worker to start ending the agent", told.notified()).await;
    assert_eq!(hub.until("gap").await, ["gap"]);
    advance(EXIT_WAIT).await;
    link.client().deliver(id.clone(), delivery("b", 2)).await.unwrap();
    assert_eq!(hub.until("b blocked").await, ["b blocked"]);
    link.client().stop(id, StopRequest::Work).await.unwrap();
    assert_eq!(hub.until("stopped").await, ["run 1 exited as asked mid-turn", "idle, ready", "stopped"]);
}

#[tokio::test]
async fn a_replaced_dial_cannot_open_a_chat_or_command_one_it_already_looked_up() {
    let sessions = Arc::new(crate::OpenSessions::default());
    let chat = SessionId::from("s");
    let first = sessions.connect();
    sessions.prepare(chat.clone(), Arc::new(Launches(|_| unreachable!()))).unwrap();
    let looked_up = SessionsLink::to(first.chat(&chat, false).unwrap());
    let next = sessions.connect();
    assert!(matches!(first.chat(&chat, true), Err(rrpc::Error::Disconnected)));
    let stop = || looked_up.client().stop(chat.clone(), StopRequest::Work);
    assert_eq!(stop().await, Err(rrpc::Error::Disconnected));
    let current = SessionsLink::to(next.chat(&chat, false).unwrap());
    current.client().stop(chat, StopRequest::Work).await.unwrap();
    sessions.close();
    sessions.exited().await.unwrap();
}
