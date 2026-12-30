#![cfg(test)]
//! A worker asked to stop over a real connection, as Worker 7 serves it.

use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::model::{AgentKind, CliSource};
use protocol::worker::executions::WorkerEvent;
use protocol::worker::preflight::{ModelDiscoveryRequest, ModelDiscoverySubmission, PreflightClient};
use rrpc::Error;
use rrpc_jobs::Job;
use tokio::sync::Notify;
use waiting::task::for_signal;

use super::running::{Running, Starting};
use super::worker_ending::{Agent, Recorded, is_pending, serves};

fn exited(recorded: &Recorded) -> bool {
    recorded.0.lock().iter().any(|event| matches!(event.value, WorkerEvent::RunExited { .. }))
}

#[tokio::test]
async fn the_answer_waits_for_no_agent_and_the_close_for_its_exit_to_be_recorded() {
    let agent = Agent::default();
    let running = Running::with(vec![("s", agent.clone())]).await;
    let (hub, recorded) = (running.dialed().await, Recorded::default());
    let _watch = recorded.follow(&hub.link, u64::MAX).await;
    let tools = running.tools.clone();
    hub.deliver("s", "a").await.unwrap();

    hub.stops_the_worker().await;
    agent.told_to_exit().await;

    assert_eq!(hub.deliver("s", "b").await, Err(Error::Unavailable));
    assert_eq!(running.executions.prepare("another".into(), Agent::default().prepared()), Err(Error::Unavailable));
    assert!(serves(&tools).await, "its tools went before it did");
    assert!(hub.is_open().await && !exited(&recorded));

    agent.exits.notify_one();
    hub.closed().await;
    recorded.ended().await;
    assert!(!serves(&tools).await);
    running.finished().await;
}

#[tokio::test]
async fn a_chat_the_hub_never_finishes_recording_keeps_the_connection_and_costs_the_other_nothing() {
    let (agent, other) = (Agent::default(), Agent::default());
    let running = Running::with(vec![("s", agent.clone()), ("t", other.clone())]).await;
    let (hub, recorded, unrecorded) = (running.dialed().await, Recorded::default(), Recorded::default());
    let _watch = recorded.follow(&hub.link, u64::MAX).await;
    let _stuck = unrecorded.follow_chat(&hub.link, "t".into(), 1).await;
    for chat in ["s", "t"] {
        hub.deliver(chat, "a").await.unwrap();
    }

    hub.stops_the_worker().await;
    for agent in [&agent, &other] {
        agent.told_to_exit().await;
        agent.exits.notify_one();
    }

    recorded.ended().await;
    assert!(hub.is_open().await, "it closed with a chat's exit unrecorded");
    unrecorded.assert_only_initial().await;

    // As at the hub's deadline.
    hub.rpc.close(Error::Disconnected);
    running.finished().await;
}

#[tokio::test]
async fn a_connection_lost_while_the_worker_stops_isnt_dialed_again_and_its_agent_still_goes_first() {
    let agent = Agent::default();
    let running = Running::with(vec![("s", agent.clone())]).await;
    let hub = running.dialed().await;
    let tools = running.tools.clone();
    hub.deliver("s", "a").await.unwrap();
    hub.stops_the_worker().await;
    agent.told_to_exit().await;

    hub.rpc.close(Error::Disconnected);
    hub.closed().await;

    assert!(serves(&tools).await, "its tools went before it did");
    assert!(!running.task.is_finished());
    agent.exits.notify_one();
    running.finished().await;
    assert!(!serves(&tools).await);
}

#[cfg(unix)]
#[tokio::test]
async fn a_preflight_that_wont_exit_holds_up_the_close_and_not_the_answer() {
    let running = Running::with(Vec::new()).await;
    let (hub, bin) = (running.dialed().await, running.room.path().join("bin"));
    let pid = running.room.path().join("pid");
    std::fs::create_dir_all(&bin).unwrap();
    // The worker has it open once it's asked something. It waits with no child, since one could outlive it.
    let script = format!("#!/bin/sh\ntrap '' TERM\nread -r asked\necho $$ > '{}'\nkill -STOP $$\n", pid.display());
    process::testing::write_program(&bin.join("codex"), script).unwrap();
    let preflight = PreflightClient::new(hub.client());
    let request = |id| {
        let (agent, cli_source) = (AgentKind::Codex, CliSource::System);
        preflight.start_models(
            Job::from_id([id; 16]),
            ModelDiscoveryRequest { agent, cli_source, login: None, timeout_ms: 60_000 },
        )
    };
    assert!(matches!(request(1).await, Ok(ModelDiscoverySubmission::Started(_))));
    let pid = super::super::tests::recorded_pid(&pid).await;

    hub.stops_the_worker().await;

    assert!(process::group_running(pid), "the answer waited for it");
    assert!(matches!(request(2).await, Ok(ModelDiscoverySubmission::Stopping)));
    hub.closed().await;
    assert!(!process::group_running(pid), "the worker closed the connection first");
    running.finished().await;
}

#[tokio::test]
async fn a_command_thats_never_answered_doesnt_keep_the_connection() {
    let asked = Arc::new(Notify::new());
    let agent = Agent::default();
    let chats = vec![("s", agent.clone())];
    let running = Starting { chats, hold_reply: Some(asked.clone()), ..Starting::new() }.run().await;
    let hub = Arc::new(running.dialed().await);
    let recorded = Recorded::default();
    let _watch = recorded.follow(&hub.link, u64::MAX).await;
    let asking = tokio::spawn({
        let hub = hub.clone();
        async move { hub.deliver("s", "a").await }
    });
    for_signal("the command to reach the worker", asked.notified()).await;

    hub.stops_the_worker().await;
    agent.told_to_exit().await;
    agent.exits.notify_one();
    hub.closed().await;
    assert!(asking.await.unwrap().is_err());
    running.finished().await;
}

#[tokio::test]
async fn a_worker_that_wasnt_asked_to_stop_dials_again_and_its_chats_go_on() {
    let agent = Agent::default();
    let running = Running::with(vec![("s", agent.clone())]).await;
    let (first, recorded) = (running.dialed().await, Recorded::default());
    let watch = recorded.follow(&first.link, u64::MAX).await;
    let tools = first.tools().await;
    first.deliver("s", "a").await.unwrap();
    waiting::task::wait("the agent to start", || {
        recorded.0.lock().iter().any(|event| matches!(event.value, WorkerEvent::PromptFailed { .. }))
    })
    .await;

    drop((watch, first));
    let next = running.dialed().await;

    assert!(is_pending(pin!(agent.told.notified())).await, "it ended its agent");
    assert_eq!(next.tools().await, tools);
    let _watch = recorded.follow(&next.link, u64::MAX).await;
    next.deliver("s", "b").await.unwrap();
    next.stops_the_worker().await;
    agent.told_to_exit().await;
    agent.exits.notify_one();
    next.closed().await;
    recorded.ended().await;
    for_signal("the worker to finish", running.task).await.unwrap().unwrap();
    assert_eq!(running.dials.load(Ordering::SeqCst), 2);
}

/// As it does once it has been without one for too long.
#[tokio::test]
async fn a_worker_without_a_hub_ends_its_agent_once_what_it_stops_with_has_gone() {
    let (agent, gone) = (Agent::default(), Arc::new(Notify::new()));
    let (chats, stops_with) = (vec![("s", agent.clone())], gone.clone().notified_owned());
    let running = Starting { chats, stops_with: Box::pin(stops_with), ..Starting::new() }.run().await;
    let hub = running.dialed().await;
    hub.deliver("s", "a").await.unwrap();
    drop(hub);
    // It has seen its connection end by then.
    waiting::task::wait("the worker to dial again", || running.dials.load(Ordering::SeqCst) > 1).await;

    gone.notify_one();

    agent.told_to_exit().await;
    assert!(!running.task.is_finished(), "it left its agent running");
    agent.exits.notify_one();
    running.ended().await;
}

#[tokio::test]
async fn a_worker_ignores_an_unknown_chat_and_a_prepared_one_that_nobody_ever_opens() {
    let running = Running::with(vec![("unused", Agent::default())]).await;
    let hub = running.dialed().await;
    assert_eq!(hub.deliver("missing", "a").await, Err(Error::Unavailable));
    assert!(matches!(hub.link.events("missing".into()).snapshot().await, Err(Error::Unavailable)));
    hub.stops_the_worker().await;
    hub.closed().await;
    running.finished().await;
}
