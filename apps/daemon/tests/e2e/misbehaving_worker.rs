#![cfg(test)]

use std::path::PathBuf;
use std::time::Duration;

use client_core::Connection;
use hub::Timers;
use process::ProcessRecord;
use protocol::model::Workspace;

use crate::support::{TIMEOUT, TestDaemon, assistant_text, patient_with_workers, wait_for_turn_end, wait_until};

/// Only the next workers in this instance read the instruction. Remove it to get a real worker again.
fn misbehave(daemon: &TestDaemon, workspace: &Workspace, how: &str) -> PathBuf {
    let file = daemon.paths().instances_dir.join(workspace.instance_id.as_str()).join("misbehave");
    std::fs::write(&file, how).unwrap();
    file
}

fn workers(daemon: &TestDaemon) -> Vec<ProcessRecord> {
    let instances = std::fs::read_dir(daemon.paths().instances_dir).unwrap().flatten();
    let recorded = instances
        .filter_map(|instance| ProcessRecord::read(&instance.path().join(protocol::paths::WORKER_RECORD_FILE)));
    recorded.filter(ProcessRecord::is_running).collect()
}

/// Creating the workspaces took real workers. A normal stop leaves the workspaces ready for their next workers
/// without waiting for a dead worker's connection to time out.
fn ready_for_stand_ins(daemon: &mut TestDaemon, client: Connection) -> Connection {
    drop(client);
    daemon.stop_hub();
    wait_until("the workers that made the workspaces to stop", || workers(daemon).is_empty());
    daemon.start_hub();
    let client = daemon.client();
    assert_eq!(client.hub_status().unwrap().workers, 0);
    client
}

/// Some stand-ins never answer, even when asked to stop.
fn end_stand_ins(daemon: &mut TestDaemon) {
    daemon.kill_hub_and_workers();
    wait_until("the stand-ins to exit", || workers(daemon).is_empty());
}

/// `None` if it hasn't returned within [`TIMEOUT`].
fn answer<T: Send + 'static>(call: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(call());
    });
    rx.recv_timeout(TIMEOUT).ok()
}

#[test]
fn a_worker_speaking_another_version_only_blocks_until_it_is_replaced() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    client.workspace_files(&workspace.id).unwrap();

    let instruction = misbehave(&daemon, &workspace, "another-version");
    let client = ready_for_stand_ins(&mut daemon, client);

    let err = client.workspace_files(&workspace.id).unwrap_err();
    assert!(err.to_string().contains("another version"), "{err}");
    let err = client.workspace_files(&workspace.id).unwrap_err();
    assert!(err.to_string().contains("another version"), "the same error, not a stuck instance: {err}");

    std::fs::remove_file(instruction).unwrap();
    client.workspace_files(&workspace.id).unwrap();
    client.session_prompt(&session.id, "say:recovered", None).unwrap();
    assert!(assistant_text(&wait_for_turn_end(&client, &session.id, 1)).ends_with("recovered"));
}

/// The workers' hello has a limit far longer than the test waits, so whatever waited for one fails the test.
#[test]
fn a_worker_that_never_answers_holds_up_neither_the_hub_nor_another_workspace() {
    let patient = Timers { hello_within: Duration::from_mins(10), ..patient_with_workers() };
    let mut daemon = TestDaemon::start_with(vec![patient.env()]);
    let client = daemon.client();
    let (hung, _) = daemon.workspace(&client);
    let (also_hung, _) = daemon.workspace(&client);
    let (fine, _) = daemon.workspace(&client);
    misbehave(&daemon, &hung, "silent");
    misbehave(&daemon, &also_hung, "silent");
    let client = ready_for_stand_ins(&mut daemon, client);
    client.workspace_files(&fine.id).unwrap();

    let (answered, answers) = std::sync::mpsc::channel();
    for id in [hung.id.clone(), also_hung.id.clone()] {
        let (paths, answered, runtime) = (daemon.paths(), answered.clone(), daemon.runtime().clone());
        std::thread::spawn(move || {
            let answer = local_hub::connect_local(&runtime, &paths, "test").unwrap().workspace_files(&id).map(drop);
            let _ = answered.send((id, answer.map_err(|e| e.to_string())));
        });
    }
    // Neither is answered meanwhile, since its worker never says hello, so an answer is a start that failed.
    wait_until("both of them to be starting a worker, beside the one that's fine", || {
        let answer = answers.try_recv().ok();
        assert!(answer.is_none(), "the hub answered for a workspace whose worker never says hello: {answer:?}");
        workers(&daemon).len() == 3
    });

    let (paths, runtime) = (daemon.paths(), daemon.runtime().clone());
    let status = answer(move || local_hub::connect_local(&runtime, &paths, "test").unwrap().hub_status().unwrap());
    assert!(status.is_some(), "hub status waited on one workspace's worker");
    let (paths, fine_id, runtime) = (daemon.paths(), fine.id.clone(), daemon.runtime().clone());
    let status =
        answer(move || local_hub::connect_local(&runtime, &paths, "test").unwrap().workspace_files(&fine_id).unwrap());
    assert!(status.is_some(), "another workspace waited on it");
    end_stand_ins(&mut daemon);
}

#[test]
fn a_worker_that_never_answers_its_hello_is_given_up_on_and_ended() {
    // Long enough for a real worker to answer, short enough to see the hub give up within the test.
    let hello = Duration::from_secs(3);
    let mut daemon = TestDaemon::start_with(vec![Timers { hello_within: hello, ..patient_with_workers() }.env()]);
    let client = daemon.client();
    let (hung, _) = daemon.workspace(&client);
    let client = ready_for_stand_ins(&mut daemon, client);

    let instruction = misbehave(&daemon, &hung, "silent");
    let (paths, hung_id, runtime) = (daemon.paths(), hung.id.clone(), daemon.runtime().clone());
    let status =
        answer(move || local_hub::connect_local(&runtime, &paths, "test").unwrap().workspace_files(&hung_id).map(drop));

    let err = status.expect("its start never gave up on it").unwrap_err();
    assert!(err.to_string().contains("didn't answer within"), "{err}");
    // It's ended as its start gives up, long before the hub would end it as a worker that didn't stop.
    wait_until("the worker that never answered to be gone", || workers(&daemon).is_empty());

    std::fs::remove_file(instruction).unwrap();
    client.workspace_files(&hung.id).unwrap();
}

/// The connection drops as the hub asks which agents the worker runs. What's checked is the hub's log until it carried
/// on, since it then ends the worker, which nothing wants.
#[test]
fn a_connection_that_drops_as_its_worker_is_taken_up_leaves_the_worker_waited_for_and_not_ended() {
    let mut daemon = TestDaemon::start_with(vec![worker::Timers::QUICK_TO_FIND_ONE_GONE.env()]);
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    client.workspace_files(&workspace.id).unwrap();
    let instruction = misbehave(&daemon, &workspace, "drops-when-asked-what-it-runs");
    let client = ready_for_stand_ins(&mut daemon, client);
    // The workspace's next worker is the stand-in, which answers as one running nothing.
    let _ = client.workspace_files(&workspace.id);
    wait_until("the stand-in to be the worker", || client.hub_status().unwrap().workers == 1);
    drop(client);

    daemon.kill_hub();
    let logged_before = std::fs::read_to_string(daemon.hub_log()).unwrap_or_default().len();
    daemon.start_hub();

    // Only a drop during recovery counts.
    let next_hub_logged = || std::fs::read_to_string(daemon.hub_log()).unwrap_or_default()[logged_before..].to_string();
    wait_until("the worker to be carried on with", || next_hub_logged().contains("recovery.worker_connected"));
    let log = next_hub_logged();
    let until_carried_on = &log[..log.find("recovery.worker_connected").unwrap()];
    assert!(!until_carried_on.contains("worker.left_running"), "the hub ended a worker whose connection only dropped");
    assert!(
        !until_carried_on.contains("recovery.worker_unreached"),
        "the worker was taken for one that couldn't be reached"
    );
    assert!(until_carried_on.contains("worker.connection_ended"), "its connection never dropped");
    std::fs::remove_file(instruction).unwrap();
    end_stand_ins(&mut daemon);
}

/// A worker from before workers said what they hold of an agent's line can't keep a prompt for when it's reached, so a
/// prompt sent while the hub can't reach one is recorded as dropped rather than left for a restart to wedge.
#[test]
#[cfg(unix)]
fn a_prompt_sent_while_an_older_worker_cant_be_reached_is_recorded_as_dropped() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    client.workspace_files(&workspace.id).unwrap();
    let instruction = misbehave(&daemon, &workspace, "older-and-quiet");
    let client = ready_for_stand_ins(&mut daemon, client);
    // The workspace's next worker is the stand-in, whose hello says nothing of what it holds.
    let _ = client.workspace_files(&workspace.id);
    wait_until("the stand-in to be the worker", || client.hub_status().unwrap().workers == 1);

    std::fs::write(instruction.with_file_name("go-quiet"), "").unwrap();
    // The hub marks the workspace disconnected, with what the stand-in's hello said, before the stand-in's link leaves
    // its workers, so once there are none, a prompt finds it marked.
    wait_until("the hub to lose the stand-in", || client.hub_status().unwrap().workers == 0);
    let (sent, _) = client.session_prompt(&session.id, "say:hello", None).unwrap();

    // The hub records that it wasn't sent after it answers, as every failure to deliver one is, so it's waited for.
    let dropped = |e: &protocol::event::SessionEvent| matches!(e.body, protocol::event::EventBody::PromptDropped { prompt } if prompt == sent);
    wait_until("the prompt to be recorded as dropped", || {
        crate::support::read_all(&client, &session.id).iter().any(dropped)
    });
    std::fs::remove_file(instruction).unwrap();
    end_stand_ins(&mut daemon);
}
