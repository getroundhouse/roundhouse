#![cfg(test)]

use protocol::event::{EventBody, ExitReason};

use crate::carrying_on::restart;
use crate::support::{
    self, TestDaemon, assistant_text, is_alive, latest_started_pid, parent_of, started_pid, wait_for_background,
    wait_until,
};

const KEPT: &str = "worker.other_build_kept";

/// Restarts the hub as an update does: the next hub is a newer build than the workers it leaves.
fn update(daemon: &mut TestDaemon) {
    daemon.env.remove(protocol::testing::ENV_TEST_BUILD);
    restart(daemon);
    daemon.start_hub();
}

#[test]
fn a_worker_from_another_build_is_replaced_once_nothing_in_its_workspace_is_at_work() {
    let mut daemon = TestDaemon::start_with(vec![
        (protocol::testing::ENV_TEST_BUILD, "older".to_string()),
        (protocol::testing::ENV_TEST_OMIT_TOOL, "get_project".to_string()),
    ]);
    let client = daemon.client();
    let (made, chat) = daemon.workspace(&client);
    let done = daemon.path("done");
    client.chat_prompt(&chat.id, &format!("background:{}", done.display()), None).unwrap();
    wait_for_background(&client, &chat.id);
    let older = parent_of(started_pid(&daemon.events(&chat.id)).unwrap());
    let changes = crate::tool_discovery::Subscription::before_update(&daemon);
    daemon.env.remove(protocol::testing::ENV_TEST_OMIT_TOOL);
    drop(client);

    update(&mut daemon);
    changes.check_update();
    // Its agent has work in the background, so the next hub carries on with the worker the agent is on, over the two
    // looks that would have stopped it with nothing at work. The hub says each time a look keeps the worker, at debug,
    // which every test daemon's hub logs its own code at.
    let kept = || std::fs::read_to_string(daemon.hub_log()).unwrap().matches(KEPT).count();
    wait_until("two looks to keep the worker from the older build", || kept() >= 2);
    assert!(is_alive(older), "the worker from the older build was stopped while its agent was at work");
    let client = daemon.client();
    let build = |client| {
        support::known(&test_hub::workspace_detail(client, &made.id).build).and_then(|build| build.said.clone())
    };
    assert_eq!(build(&client).as_deref(), Some("older"), "the workspace doesn't say its worker is the older build");
    std::fs::write(&done, "").unwrap();
    daemon.wait_for_turn_end(&client, &chat.id, 2);
    wait_until("the worker from the older build to stop", || !is_alive(older));
    wait_until("the workspace to say its next worker is the hub's build", || build(&client).is_none());

    client.chat_prompt(&chat.id, "recall", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 3);
    assert_ne!(parent_of(latest_started_pid(&events).unwrap()), older, "an agent on a worker of the hub's build");
    assert!(assistant_text(&events).contains("background:"), "the conversation went on: {events:#?}");
    let builds: Vec<_> = events
        .iter()
        .filter_map(|event| match &event.body {
            EventBody::AgentStarted { build, previous_build, .. } => {
                Some((build.as_deref(), previous_build.as_deref()))
            }
            _ => None,
        })
        .collect();
    let [(Some("older"), None), (Some(newer), Some("older"))] = builds[..] else {
        panic!("the chat doesn't say it was updated from the older build: {builds:?}");
    };
    assert_ne!(newer, "older");
    let exits: Vec<_> = events
        .iter()
        .filter_map(|event| match event.body {
            EventBody::AgentExited { reason, .. } => Some(reason),
            _ => None,
        })
        .collect();
    assert_eq!(exits, [ExitReason::Requested], "stopped as asked, which a chat says nothing of");
}
