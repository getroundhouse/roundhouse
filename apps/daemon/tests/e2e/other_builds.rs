#![cfg(test)]

use protocol::event::{EventBody, ExitReason};
use protocol::model::{Observation, SessionStatus};

use crate::carrying_on::restart;
use crate::support::{
    self, TestDaemon, assistant_text, is_alive, latest_started_pid, parent_of, read_all, started_pid, wait_for_status,
    wait_for_turn_end, wait_until,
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
    let mut daemon = TestDaemon::start_with(vec![(protocol::testing::ENV_TEST_BUILD, "older".to_string())]);
    let client = daemon.client();
    let (made, session) = daemon.workspace(&client);
    let done = daemon.path("done");
    client.session_prompt(&session.id, &format!("background:{}", done.display()), None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Background);
    let older = parent_of(started_pid(&read_all(&client, &session.id)).unwrap());
    assert_eq!(crate::tools::roundhouse_version(&daemon), "older");
    drop(client);

    update(&mut daemon);
    // Its agent has work in the background, so the next hub carries on with the worker the agent is on, over the two
    // looks that would have stopped it with nothing at work. The hub says each time a look keeps the worker, at debug,
    // which every test daemon's hub logs its own code at.
    let kept = || std::fs::read_to_string(daemon.hub_log()).unwrap().matches(KEPT).count();
    wait_until("two looks to keep the worker from the older build", || kept() >= 2);
    assert!(is_alive(older), "the worker from the older build was stopped while its agent was at work");
    let client = daemon.client();
    let build = |client| {
        support::at_the_hub(client, |observation| match observation {
            Observation::WorkspaceWorkerBuild { workspace_id, build, .. } if *workspace_id == made.id => {
                support::known(build).and_then(|build| build.said.clone())
            }
            _ => None,
        })
    };
    assert_eq!(build(&client).as_deref(), Some("older"), "the workspace doesn't say its worker is the older build");
    assert_eq!(
        crate::tools::roundhouse_version(&daemon),
        protocol::Build::UNSTAMPED.version(),
        "the same worker now serves the new hub's definitions"
    );
    std::fs::write(&done, "").unwrap();
    wait_for_turn_end(&client, &session.id, 2);
    wait_until("the worker from the older build to stop", || !is_alive(older));
    wait_until("the workspace to say its next worker is the hub's build", || build(&client).is_none());

    client.session_prompt(&session.id, "recall", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 3);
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
