use process::ProcessRecord;
use protocol::event::EventBody;
use protocol::model::{AgentKind, ChatId, RunId};

use crate::support::{TestDaemon, wait_until};

#[test]
fn restarting_one_agent_ends_its_counters_and_leaves_the_other_processes_measurable() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, first) = daemon.workspace(&client);
    let second = test_hub::create_chat(&client, &workspace.id, AgentKind::Claude);
    let second = test_hub::listed_chat(&client, &second);
    for chat in [&first, &second] {
        crate::support::prompt_and_wait(&client, &chat.id, "say:ready");
    }

    let agent = |chat: &ChatId, run: RunId| {
        let pid = daemon
            .events(chat)
            .iter()
            .find_map(|e| match e.body {
                EventBody::AgentStarted { pid, .. } if e.run == Some(run) => Some(pid),
                _ => None,
            })
            .unwrap();
        daemon.recorded_processes(&workspace).into_iter().find(|r| r.pid == pid).unwrap()
    };
    let run = |chat| test_hub::listed_chat(&client, chat).agent.capabilities.unwrap().run;
    let original = run(&first.id);
    let before = agent(&first.id, original);
    let sibling = agent(&second.id, run(&second.id));
    let [hub, worker] = [daemon.hub_pid(), daemon.worker_pid()]
        .map(|pid| ProcessRecord { pid, started: process::start_time(pid).unwrap() });
    for record in [&hub, &worker, &before, &sibling] {
        assert_measurable(record);
    }

    client
        .send(|api: protocol::client::chat_controls::ChatControlsClient| api.restart(first.id.clone(), original, false))
        .wait()
        .unwrap()
        .unwrap();
    wait_until("the replacement run", || {
        test_hub::listed_chat(&client, &first.id).agent.capabilities.is_some_and(|c| c.run != original)
    });
    let replacement = run(&first.id);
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
