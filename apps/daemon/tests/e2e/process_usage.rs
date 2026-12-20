use process::ProcessRecord;
use protocol::capability::settings::Settings;
use protocol::event::EventBody;
use protocol::model::{AgentKind, RunId, SessionId};

use crate::support::{TestDaemon, read_all, wait_for_turn_end, wait_until};

#[test]
fn restarting_one_agent_ends_its_counters_and_leaves_the_other_processes_measurable() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, first) = daemon.workspace(&client);
    let second = client.session_create(&workspace.id, AgentKind::Claude, Settings::default(), None).unwrap();
    for chat in [&first, &second] {
        client.session_prompt(&chat.id, "say:ready", None).unwrap();
        wait_for_turn_end(&client, &chat.id, 1);
    }

    let agent = |chat: &SessionId, run: RunId| {
        let pid = read_all(&client, chat)
            .iter()
            .find_map(|e| match e.body {
                EventBody::AgentStarted { pid, .. } if e.run == Some(run) => Some(pid),
                _ => None,
            })
            .unwrap();
        daemon.recorded_processes(&workspace).into_iter().find(|r| r.pid == pid).unwrap()
    };
    let run = |chat| test_hub::listed_session(&client, chat).agent_capabilities.unwrap().run;
    let original = run(&first.id);
    let before = agent(&first.id, original);
    let sibling = agent(&second.id, run(&second.id));
    let [hub, worker] = [daemon.hub_pid(), daemon.worker_pid()]
        .map(|pid| ProcessRecord { pid, started: process::start_time(pid).unwrap() });
    for record in [&hub, &worker, &before, &sibling] {
        assert_measurable(record);
    }

    let restarted = client.session_restart_agent(&first.id, original, false).unwrap();
    let replacement = restarted.agent_capabilities.unwrap().run;
    assert_ne!(replacement, original);
    wait_until("the original agent's process to end", || !before.is_running());
    assert_eq!(before.usage(), None);
    for record in [&hub, &worker, &agent(&first.id, replacement), &sibling] {
        assert_measurable(record);
    }
}

fn assert_measurable(record: &ProcessRecord) {
    let usage = record.usage().unwrap();
    assert!(usage.cpu.is_some());
    assert!(usage.resident_bytes.is_some_and(|bytes| bytes > 0));
}
