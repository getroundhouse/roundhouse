//! What the hub records of a setup script, and what waits on it, are the hub's own tests, in its `hub/workspaces`.

#![cfg(test)]

use std::path::PathBuf;

use client_core::{ClientError, ListWatch};
use protocol::client::ErrorCode;
use protocol::client::workspaces::WorkspacesClient;
use protocol::model::{PORTS_PER_WORKSPACE, SetupStatus, WorkspaceId};

use crate::support::{
    TestDaemon, a_sleep_unique_to_this_run, assistant_text, commit_settings, git, is_alive, parent_of,
    patient_with_workers, signal, wait_for_pid, wait_for_setup, wait_for_turn_end, wait_until, workspace,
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

/// Skips the setup the app shows.
fn skip_setup(daemon: &TestDaemon, workspace: &WorkspaceId) {
    let app = daemon.hub();
    let shown = ListWatch::new(app.hub().client::<WorkspacesClient>().running_setup(workspace.clone()));
    let running = || shown.fresh().unwrap().and_then(|progress| progress.running);
    wait_until("the app to show setup running", || running().is_some());
    let attempt = running().unwrap().attempt;
    let skipping = app.hub().send(|api: WorkspacesClient| api.skip_setup(workspace.clone(), attempt));
    assert_eq!(skipping.wait(), Ok(Ok(())));
}

#[test]
fn skipping_setup_ends_its_script_then_delivers_what_waited_and_it_can_be_run_again() {
    let daemon = TestDaemon::start();
    let needle = a_sleep_unique_to_this_run();
    commit_settings(&daemon, &format!("[scripts]\nsetup = \"{needle}\"\n"));
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    let script = wait_for_pid("the script to start", &needle);
    client.session_prompt(&session.id, "say:hello", None).unwrap();

    skip_setup(&daemon, &workspace.id);

    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Failed { code: None });
    assert!(!is_alive(script), "setup ended before its script had gone");
    assert_eq!(assistant_text(&wait_for_turn_end(&client, &session.id, 1)), "hello");

    client.workspace_rerun_setup(&workspace.id).unwrap();
    wait_for_pid("the script to start again", &needle);
    let err = client.workspace_rerun_setup(&workspace.id).unwrap_err();
    assert!(matches!(err, ClientError::Api(e) if e.code == ErrorCode::Conflict), "already running");
}

/// Skipped as soon as the workspace exists, which is before the worker has started the script.
#[test]
fn setup_skipped_before_its_script_has_started_still_ends() {
    let daemon = TestDaemon::start();
    commit_settings(&daemon, "[scripts]\nsetup = \"sleep 60\"\n");
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);

    skip_setup(&daemon, &workspace.id);

    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Failed { code: None });
}

#[test]
fn setup_carries_on_through_a_hub_that_was_killed_and_the_next_hub_hears_how_it_ended() {
    let mut daemon = TestDaemon::start();
    let done = daemon.path("setup-may-finish");
    let ran = daemon.path("setup-ran");
    let script = format!("echo ran >> {}; until test -f {}; do sleep 0.05; done", ran.display(), done.display());
    commit_settings(&daemon, &format!("[scripts]\nsetup = \"{script}\"\n"));
    let client = daemon.client();
    let (made, _) = daemon.workspace(&client);
    wait_until("the script to start", || ran.exists());
    drop(client);

    daemon.kill_hub();
    daemon.start_hub();

    let client = daemon.client();
    assert_eq!(workspace(&client, &made.id).setup, SetupStatus::Running);
    std::fs::write(&done, "").unwrap();
    assert_eq!(wait_for_setup(&client, &made.id), SetupStatus::Succeeded);
    assert_eq!(std::fs::read_to_string(&ran).unwrap(), "ran\n", "the script ran again");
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
        test_hub::active_workspaces(&client).into_iter().find(|w| w.id == workspace.id).unwrap().setup,
        SetupStatus::Failed { code: None },
        "it never finished"
    );
    client.workspace_rerun_setup(&workspace.id).unwrap();
    let script = wait_for_pid("the script to start again", &needle);
    // Only what the worker has recorded can be stopped after it, and it records the script just after starting it.
    wait_until("the worker to record the script", || {
        daemon.recorded_processes(&workspace).iter().any(|record| record.pid == script)
    });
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
