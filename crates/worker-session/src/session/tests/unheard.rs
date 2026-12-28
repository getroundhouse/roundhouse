#![cfg(test)]
//! An agent whose output ended without it being seen to exit, so it may still be running.

use std::sync::Arc;

use agents::AgentProcess;
use agents::testing::Stubborn;
use protocol::model::RunId;
use serde_json::json;
use tokio::sync::mpsc;
use waiting::Gate;

use super::cancelling::{SlowChat, runs_out};
use super::gone::turned_away;
use super::harness::{Chat, launching, selection};
use crate::session::{Delivery, Launch};

#[tokio::test(start_paused = true)]
async fn losing_output_during_launch_blocks_the_first_prompt() {
    let mut chat = Chat::new(&json!([])).await;
    let starts = Gate::closed();
    let starting = starts.clone();
    let launch = Launch::new(RunId::new(1), selection(), move |_, _| {
        Box::pin(async move {
            starting.opened().await;
            Ok(Arc::new(Stubborn::new(mpsc::channel(1).0, Arc::default())) as Arc<dyn AgentProcess>)
        })
    });
    chat.hub.deliver(Delivery { launch: launching(launch), ..chat.delivery("a", 1) }).unwrap();
    chat.until("starting, run 1 launching").await;

    starts.open();

    assert_eq!(chat.until("a blocked").await, ["starting, run 1", "idle, run 1", "a blocked"]);
}

#[tokio::test(start_paused = true)]
async fn losing_output_after_a_refusal_blocks_delivery_until_a_stop_confirms_exit() {
    let SlowChat { mut chat, output, told_to_exit, exits, .. } = turned_away().await;
    let now = tokio::time::Instant::now();
    drop(output);
    assert_eq!(chat.until("b blocked").await, ["idle, run 1", "b blocked"]);

    assert_eq!(tokio::time::Instant::now(), now);
    chat.hub.stop().unwrap();
    waiting::task::for_signal("the agent to be told to exit", told_to_exit.notified()).await;
    runs_out().await;
    assert_eq!(chat.until("stop failed").await, ["terminating, run 1", "idle, run 1", "stop failed"]);
    chat.deliver("c", 3);
    assert_eq!(chat.until("c blocked").await, ["c blocked"]);

    chat.hub.stop().unwrap();
    exits.open();
    assert_eq!(chat.until("stopped").await, ["terminating, run 1", "run 1 exited as asked", "idle, ready", "stopped"]);
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_process_wait_leaves_the_steer_outstanding_even_after_stop_and_reconnect() {
    use protocol::worker::sessions::WorkerEvent;
    use test_worker::SessionsLink;
    use tokio::time::Instant;

    use super::harness::{accepted, started};
    use super::serving::Hub;

    let rules = json!([
        {"on":"turn/start","actions":[accepted("one"), started("one")]},
        {"on":"turn/steer","actions":["account-ready"]},
    ]);
    let chat = super::shared_connection::Chat::new("s", &rules);
    let connect = || Arc::new(SessionsLink::to(chat.connect().1));
    let mut link = connect();
    let mut hub = Hub::open(&link, &chat.id, None).await;
    hub.catch_up().await;
    chat.deliver(&link.client(), "a", 1).await;
    hub.until("a accepted in one").await;
    chat.deliver(&link.client(), "b", 2).await;
    waiting::task::wait("Codex to read the steer", || chat.has("account-ready")).await;
    process::testing::reap(process::ProcessRecord::read(&chat.room.path().join("pid")).unwrap().pid);
    assert_eq!(hub.until("running one, run 1").await, ["running one, run 1"]);
    tokio::time::pause();
    let lost = Instant::now();
    let why = "lost track of the agent, so it may still be running";
    for _ in 0..2 {
        chat.stop(&link.client()).await;
        assert_eq!(hub.until("running one, run 1").await, ["terminating, run 1", "running one, run 1"]);
        let failed = hub.next().await;
        let WorkerEvent::StopFailed { cause } = failed else { panic!("{failed:?}") };
        assert_eq!(cause, why);
        assert_eq!(Instant::now(), lost, "nothing more can be learned by waiting");
        link = connect();
        hub = Hub::open(&link, &chat.id, Some(hub.cursor())).await;
        assert_eq!(hub.catch_up_in_words().await, ["b outstanding"]);
        assert!(chat.has("pid"));
    }
    assert_eq!(chat.offer(&link.client(), "c", 3).await, Err(rrpc::Error::Conflict));
    chat.session.close();
    assert_eq!(chat.session.exited().await, Err(why.to_owned()));
    assert_eq!(Instant::now(), lost);
}
