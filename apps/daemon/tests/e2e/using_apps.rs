//! The `computer` server's tools on a real hub and worker, with each chat's helper using pretend apps, as
//! `computer-helper-standin` says.

use std::path::PathBuf;

use protocol::client::switches::{SetOutcome, Switch};
use protocol::model::Workspace;
use protocol::paths::AGENTS_DIR;

use crate::support::{TestDaemon, calls, wait_until};

const OPEN: &str = r#"mcp:computer/open_app {"app":"TextEdit"}"#;

fn with_a_stand_in() -> TestDaemon {
    let stand_in = env!("CARGO_BIN_FILE_COMPUTER_HELPER_STANDIN_computer_helper_standin");
    TestDaemon::start_with(vec![(protocol::testing::ENV_TEST_COMPUTER_HELPER, stand_in.to_owned())])
}

/// The records of the workspace's helpers that are running, which the worker keeps beside its agents'.
fn helpers(daemon: &TestDaemon, workspace: &Workspace) -> Vec<PathBuf> {
    let agents = daemon.paths().instances_dir.join(workspace.instance_id.as_str()).join(AGENTS_DIR);
    let records = std::fs::read_dir(agents).into_iter().flatten().map(|entry| entry.unwrap().path());
    records.filter(|record| record.file_name().unwrap().to_string_lossy().starts_with("computer-")).collect()
}

/// The hub starts a new run for the same chat. Its CLI can use apps through a new helper until the hub turns
/// computer use off. The next call still reaches the hub and its refusal ends that helper.
#[test]
fn restarting_the_agent_gives_it_a_new_helper_and_turning_computer_use_off_ends_it_on_the_next_call() {
    let daemon = with_a_stand_in();
    let client = daemon.client();
    assert_eq!(client.set_switch(Switch::Computer, true).unwrap(), SetOutcome::Applied);
    let (workspace, chat) = daemon.workspace(&client);

    let opened = calls::run(&daemon, &client, &chat.id, OPEN, 1);
    let given_while_on = daemon.last_given_servers();
    let helpers_while_on = helpers(&daemon, &workspace);
    let run = test_hub::listed_chat(&client, &chat.id).agent.capabilities.unwrap().run;
    client
        .send(|api: protocol::client::chat_controls::ChatControlsClient| api.restart(chat.id.clone(), run, false))
        .wait()
        .unwrap()
        .unwrap();
    wait_until("the replacement run", || {
        test_hub::listed_chat(&client, &chat.id).agent.capabilities.is_some_and(|c| c.run != run)
    });
    wait_until("the previous run's helper to exit", || helpers(&daemon, &workspace).is_empty());
    let resumed = calls::run(&daemon, &client, &chat.id, OPEN, 2);
    assert!(matches!(resumed.as_slice(), [(said, false)] if said.contains("Opened TextEdit")), "{resumed:?}");
    let current = helpers(&daemon, &workspace);
    assert_eq!(current.len(), 1);
    assert_ne!(current, helpers_while_on);
    assert_eq!(client.set_switch(Switch::Computer, false).unwrap(), SetOutcome::Applied);
    let refused = calls::run(&daemon, &client, &chat.id, OPEN, 3);

    assert_eq!(given_while_on, ["computer", "roundhouse"]);
    let [(said, false)] = opened.as_slice() else { panic!("one call that worked: {opened:?}") };
    assert!(said.contains("Opened TextEdit"), "the helper's answer: {said}");
    assert_eq!(helpers_while_on.len(), 1, "{helpers_while_on:?}");
    let [(said, true)] = refused.as_slice() else { panic!("one call that failed: {refused:?}") };
    assert!(said.contains("Computer use is off."), "{said}");
    wait_until("the chat's helper to end once it's off", || helpers(&daemon, &workspace).is_empty());
}

/// No test runs the real helper, which would show a display on the screen of whoever runs it, so in one that names no
/// stand-in a chat's helper isn't there to start.
#[test]
fn a_chat_in_a_test_that_names_no_stand_in_starts_no_helper() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    assert_eq!(client.set_switch(Switch::Computer, true).unwrap(), SetOutcome::Applied);
    let (_, chat) = daemon.workspace(&client);

    let called = calls::run(&daemon, &client, &chat.id, OPEN, 1);

    let [(said, true)] = called.as_slice() else { panic!("one call that failed: {called:?}") };
    assert!(said.contains("couldn't be started"), "{said}");
}
