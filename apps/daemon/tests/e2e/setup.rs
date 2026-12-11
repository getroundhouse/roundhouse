//! What the hub records of a setup script, and what waits on it, are the hub's own tests, in its `hub/workspaces`.

#![cfg(test)]

use std::path::PathBuf;
use std::process::Command;

use client_core::{ClientError, Connection};
use process::ProcessRecord;
use protocol::client::ErrorCode;
use protocol::model::{PORTS_PER_WORKSPACE, SetupStatus, Workspace};
use protocol::paths::AGENTS_DIR;

use crate::cut_off::{cut_off, mended};
use crate::support::{
    Gate, TestDaemon, assistant_text, commit_settings, git, is_alive, parent_of, patient_with_workers, read_all,
    signal, started_pid, wait_for_setup, wait_for_turn_end, wait_until,
};

#[test]
fn a_new_workspace_gets_its_local_files_and_runs_the_setup_script_with_conductors_variables() {
    let daemon = TestDaemon::start();
    std::fs::write(daemon.repo().join(".gitignore"), ".env*\n").unwrap();
    std::fs::write(daemon.repo().join(".env.local"), "SECRET=1\n").unwrap();
    git(&daemon.repo(), &["add", ".gitignore"]);
    git(&daemon.repo(), &["commit", "-qm", "ignore"]);
    commit_settings(
        &daemon,
        r#"[scripts]
setup = """
test -f .env.local && echo found-env
echo "$CONDUCTOR_WORKSPACE_NAME $CONDUCTOR_PORT $CONDUCTOR_ROOT_PATH" > setup-ran.txt
"""
"#,
    );
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Succeeded);

    let worktree = PathBuf::from(workspace.path.clone().unwrap());
    assert_eq!(std::fs::read_to_string(worktree.join(".env.local")).unwrap(), "SECRET=1\n");
    let ran = std::fs::read_to_string(worktree.join("setup-ran.txt")).unwrap();
    assert!(ran.starts_with(&format!("{} 55000 ", workspace.name)), "{ran}");
    assert!(ran.trim_end().ends_with("repo"), "{ran}");
    let log = client.workspace_setup_log(&workspace.id).unwrap();
    assert!(log.contains("Copied .env.local") && log.contains("found-env"), "{log}");
}

/// The app won't replace a hub that says this, since restarting would cut the script off.
#[test]
fn a_hub_reports_a_setup_for_as_long_as_it_runs() {
    let daemon = TestDaemon::start();
    commit_settings(&daemon, "[scripts]\nsetup = \"touch started.txt; sleep 60\"\n");
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    let worktree = PathBuf::from(workspace.path.clone().unwrap());
    wait_until("the script to start", || worktree.join("started.txt").exists());

    assert_eq!(client.hub_status().unwrap().running_setups, 1);

    client.session_cancel(&session.id).unwrap();
    wait_until("the hub to stop reporting it", || client.hub_status().unwrap().running_setups == 0);
}

/// Archiving carries on after its client has gone, so the app won't replace a hub that says this.
#[test]
fn a_hub_reports_a_request_for_as_long_as_it_works_on_it() {
    let daemon = TestDaemon::start();
    let (marker, held) = (daemon.path("archive-started"), Gate::new(&daemon, "archiving"));
    let script = format!("touch {}; {}", marker.display(), held.shell_wait());
    commit_settings(&daemon, &format!("[scripts]\narchive = \"{script}\"\n"));
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    assert_eq!(client.hub_status().unwrap().requests, 1, "only this request");

    let archiving = daemon.client();
    let id = workspace.id.clone();
    let archive = std::thread::spawn(move || archiving.workspace_archive(&id, true));
    wait_until("the archive script to start", || marker.exists());

    assert_eq!(client.hub_status().unwrap().requests, 2);
    held.open();
    archive.join().unwrap().unwrap();
    assert_eq!(client.hub_status().unwrap().requests, 1);
}

#[test]
fn stopping_interrupts_a_running_setup_and_it_can_be_run_again() {
    let daemon = TestDaemon::start();
    commit_settings(&daemon, "[scripts]\nsetup = \"touch started.txt; sleep 60\"\n");
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    let worktree = PathBuf::from(workspace.path.clone().unwrap());
    wait_until("the script to start", || worktree.join("started.txt").exists());
    let (waiting, _) = client.session_prompt(&session.id, "say:hello", None).unwrap();

    client.session_cancel(&session.id).unwrap();
    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Failed { code: None });
    // The prompt that waited for setup is taken back by the stop, so it never reaches the agent.
    let events = read_all(&client, &session.id);
    let dropped = |e: &protocol::event::SessionEvent| matches!(e.body, protocol::event::EventBody::PromptDropped { prompt } if prompt == waiting);
    assert!(events.iter().any(dropped), "{events:#?}");
    assert!(!assistant_text(&events).contains("hello"));

    std::fs::remove_file(worktree.join("started.txt")).unwrap();
    client.workspace_rerun_setup(&workspace.id).unwrap();
    wait_until("the script to start again", || worktree.join("started.txt").exists());
    let err = client.workspace_rerun_setup(&workspace.id).unwrap_err();
    assert!(matches!(err, ClientError::Api(e) if e.code == ErrorCode::Conflict), "already running");
}

/// Stopped as soon as the workspace exists, which is before the worker has started the script.
#[test]
fn stopping_setup_before_its_script_has_started_still_stops_it() {
    let daemon = TestDaemon::start();
    commit_settings(&daemon, "[scripts]\nsetup = \"sleep 60\"\n");
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);

    client.session_cancel(&session.id).unwrap();

    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Failed { code: None });
}

/// Returns the pid from the look that found it, rather than a second, which can find nothing just after the first
/// found it.
fn wait_for_pid(what: &str, pattern: &str) -> u32 {
    let mut found = None;
    wait_until(what, || {
        let out = Command::new("pgrep").args(["-f", pattern]).output().unwrap();
        found = String::from_utf8_lossy(&out.stdout).split_whitespace().next().and_then(|p| p.parse().ok());
        found.is_some()
    });
    found.unwrap()
}

/// Whether the workspace's worker has recorded `pid` as a process that would outlive it.
fn recorded(daemon: &TestDaemon, workspace: &Workspace, pid: u32) -> bool {
    let instance = daemon.paths().instances_dir.join(workspace.instance_id.to_string());
    let records = std::fs::read_dir(instance.join(AGENTS_DIR)).into_iter().flatten().flatten();
    records.filter_map(|record| ProcessRecord::read(&record.path())).any(|record| record.pid == pid)
}

/// Unique to this run, since another checkout's tests can be running at once.
fn a_sleep_unique_to_this_run() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    format!("sleep {}.{:09}", 7000 + std::process::id() % 1000, now.subsec_nanos())
}

/// Returns the workspace and the PIDs of the agent and of the script. The script ends at once the first time, since a
/// prompt waits for setup, and the hub keeps the worker only of a workspace that has an agent.
fn an_idle_agent_beside_a_running_setup(daemon: &TestDaemon, client: &Connection) -> (Workspace, u32, u32) {
    let (sleep, long) = (a_sleep_unique_to_this_run(), daemon.path("long-setup"));
    commit_settings(daemon, &format!("[scripts]\nsetup = \"test -f {} && exec {sleep}; true\"\n", long.display()));
    let (workspace, session) = daemon.workspace(client);
    client.session_prompt(&session.id, "say:hello", None).unwrap();
    let agent = started_pid(&wait_for_turn_end(client, &session.id, 1)).unwrap();
    std::fs::write(&long, "").unwrap();
    client.workspace_rerun_setup(&workspace.id).unwrap();
    (workspace, agent, wait_for_pid("the script to start", &sleep))
}

/// The hub can't hear how the script ends once the connection it asked on has dropped, and running setup again would
/// start a second, so it stops the script as it takes the worker up again.
#[test]
fn a_setup_script_running_as_its_workers_connection_drops_is_stopped_once_the_worker_is_back() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, agent, script) = an_idle_agent_beside_a_running_setup(&daemon, &client);

    let worker = cut_off(&daemon);
    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Failed { code: None });
    assert!(is_alive(script), "the drop left the script running");
    mended(&daemon, worker);

    wait_until("the hub to stop the script", || !is_alive(script));
    assert!(is_alive(agent), "by asking the worker, which went on with its agent");
}

#[test]
fn a_setup_script_left_running_by_a_hub_that_was_killed_is_stopped_by_the_next_hub() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, agent, script) = an_idle_agent_beside_a_running_setup(&daemon, &client);
    drop(client);

    daemon.kill_hub();
    assert!(is_alive(script), "the crash left the script running");
    daemon.start_hub();

    let client = daemon.client();
    wait_until("the next hub to stop the script", || !is_alive(script));
    assert!(is_alive(agent), "by asking the worker, which it kept for its agent");
    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Failed { code: None }, "it never finished");
}

#[test]
fn a_setup_script_stops_with_its_hub_and_with_a_killed_worker() {
    let mut daemon = TestDaemon::start_with(vec![patient_with_workers().env()]);
    let needle = a_sleep_unique_to_this_run();
    commit_settings(&daemon, &format!("[scripts]\nsetup = \"{needle}\"\n"));
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    let script = wait_for_pid("the script to start", &needle);

    // A clean stop, long before the hub would give up waiting on its worker.
    client.hub_shutdown().unwrap();
    let mut hub = daemon.hub.take().unwrap();
    wait_until("the hub to exit", || !matches!(hub.try_wait(), Ok(None)));
    wait_until("the script to stop with it", || !is_alive(script));
    drop(client);

    // A killed worker, which can't clean up after itself.
    daemon.start_hub();
    let client = daemon.client();
    assert_eq!(
        client.workspace_list(false).unwrap().into_iter().find(|w| w.id == workspace.id).unwrap().setup,
        SetupStatus::Failed { code: None },
        "it never finished"
    );
    client.workspace_rerun_setup(&workspace.id).unwrap();
    let script = wait_for_pid("the script to start again", &needle);
    // Only what the worker has recorded can be stopped after it, and it records the script just after starting it.
    wait_until("the worker to record the script", || recorded(&daemon, &workspace, script));
    // The script's parent, which runs it in its own process group.
    signal(parent_of(script), libc::SIGKILL);
    wait_until("the script to be stopped", || !is_alive(script));
}

#[test]
fn archiving_runs_the_archive_script_and_a_failure_blocks_unless_forced() {
    let daemon = TestDaemon::start();
    let marker = daemon.path("archived-marker");
    commit_settings(&daemon, &format!("[scripts]\narchive = \"touch {} && exit 1\"\n", marker.display()));
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    wait_for_setup(&client, &workspace.id);

    let err = client.workspace_archive(&workspace.id, false).unwrap_err();
    assert!(matches!(&err, ClientError::Api(e) if e.code == ErrorCode::NeedsForce), "{err}");
    assert!(err.to_string().contains("archive script"), "{err}");
    assert!(marker.exists());
    assert!(PathBuf::from(workspace.path.clone().unwrap()).exists(), "a failed script leaves the workspace alone");

    client.workspace_archive(&workspace.id, true).unwrap();
    assert!(!PathBuf::from(workspace.path.unwrap()).exists());
}

#[test]
fn the_agent_sees_the_workspace_variables_and_each_workspace_has_its_own_ports() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (first, session) = daemon.workspace(&client);
    let (second, _) = daemon.workspace(&client);
    assert_eq!(second.port_base, first.port_base + PORTS_PER_WORKSPACE);
    client
        .session_prompt(
            &session.id,
            "env:CONDUCTOR_PORT; env:CONDUCTOR_SESSION_ID; env:CONDUCTOR_WORKSPACE_PATH; env:CONDUCTOR_IS_LOCAL",
            None,
        )
        .unwrap();
    let text = assistant_text(&wait_for_turn_end(&client, &session.id, 1));
    assert!(text.contains(&format!("CONDUCTOR_PORT={}", first.port_base)), "{text}");
    assert!(text.contains(&format!("CONDUCTOR_SESSION_ID={}", session.id)), "{text}");
    assert!(text.contains(&format!("CONDUCTOR_WORKSPACE_PATH={}", first.path.unwrap())), "{text}");
    assert!(text.contains("CONDUCTOR_IS_LOCAL=1"), "{text}");
}
