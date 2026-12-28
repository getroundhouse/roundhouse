#![cfg(test)]

use std::path::PathBuf;

use client_core::Connection;
use process::ProcessRecord;
use protocol::model::Workspace;

use crate::support::{TIMEOUT, TestDaemon, patient_with_workers, wait_for_setup, wait_until};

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

/// Its hub admits it, and then hears nothing from it.
#[test]
fn a_worker_that_never_answers_is_given_up_on_and_ended_and_holds_up_no_other_workspace() {
    let mut daemon = TestDaemon::start_with(vec![patient_with_workers().env()]);
    let client = daemon.client();
    let (hung, _) = daemon.workspace(&client);
    let (fine, _) = daemon.workspace(&client);
    // The next hub would start a worker to find out how an unfinished setup ended.
    for workspace in [&hung, &fine] {
        wait_for_setup(&client, &workspace.id);
    }
    let instruction = misbehave(&daemon, &hung, "silent");
    let client = ready_for_stand_ins(&mut daemon, client);

    let (paths, hung_id, runtime) = (daemon.paths(), hung.id.clone(), daemon.runtime().clone());
    let asking = std::thread::spawn(move || {
        local_hub::connect_local(&runtime, &paths, "test").unwrap().workspace_files(&hung_id).map(drop)
    });
    wait_until("the hub to be starting the worker that never answers", || workers(&daemon).len() == 1);
    client.workspace_files(&fine.id).unwrap();

    waiting::thread::until(TIMEOUT, "its start never gave up on it", || asking.is_finished());
    let err = asking.join().unwrap().unwrap_err();
    assert!(err.to_string().contains("didn't answer in time"), "{err}");
    // It's ended as its start gives up, long before the hub would end it as a worker that didn't stop.
    wait_until("the worker that never answered to be gone", || workers(&daemon).len() == 1);

    std::fs::remove_file(instruction).unwrap();
    client.workspace_files(&hung.id).unwrap();
}
