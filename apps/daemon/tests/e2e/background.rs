//! What the hub's record makes of the adapter's lists is tested in `session::tests::status`,
//! `hub::sessions::tests::background` and `hub::sessions::tests::chats`.

#![cfg(test)]

use protocol::event::{EventBody, TaskKind};
use protocol::model::SessionStatus;

use crate::support::{
    TestDaemon, assistant_text, is_alive, read_all, signal, started_pid, wait_for_status, wait_for_turn_end, wait_until,
};

#[test]
fn work_left_in_the_background_keeps_the_agent_at_work_until_it_finishes() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let done = daemon.path("done");
    client.session_prompt(&session.id, &format!("background:{}; say:started", done.display()), None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Background);

    // An update waits on it, what it said is a reply, and its record says what's running.
    assert_eq!(client.hub_status().unwrap().running_sessions, 1);
    let waiting = test_hub::listed_session(&client, &session.id);
    assert!(waiting.has_reply());
    let described: Vec<_> = waiting.background_tasks.iter().map(|t| (t.description.clone(), t.kind)).collect();
    assert_eq!(described, [(Some(format!("Wait for {}", done.display())), TaskKind::Command)]);

    // The turn it starts by itself begins with no state event, and is a turn all the same, with its own reply.
    std::fs::write(&done, "").unwrap();
    let events = wait_for_turn_end(&client, &session.id, 2);
    assert!(assistant_text(&events).ends_with(&format!("finished {}", done.display())), "{}", assistant_text(&events));
    assert!(events.iter().any(|e| matches!(&e.body, EventBody::AgentTasks { tasks, .. } if tasks.is_empty())));
    let finished = test_hub::listed_session(&client, &session.id);
    assert!(finished.reply_seq > waiting.reply_seq, "{} after {}", finished.reply_seq, waiting.reply_seq);
    assert_eq!(finished.status, SessionStatus::Idle);
    assert!(finished.background_tasks.is_empty());
    // The session is idle in the store before the hub updates its count from the live session.
    wait_until("the hub to count no running sessions", || client.hub_status().unwrap().running_sessions == 0);
}

/// Each list the agent writes is the whole list, so the last one is empty. Only a run of the fake agent, whose tasks
/// each end on a separate thread, shows that its last list is the list as it is.
#[test]
fn several_tasks_ending_together_leave_the_chat_idle_with_none_listed() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let files = Vec::from_fn(5, |at| daemon.path(&format!("done-{at}")));
    let each: Vec<_> = files.iter().map(|file| format!("background:{}", file.display())).collect();
    let now = || test_hub::listed_session(&client, &session.id);
    client.session_prompt(&session.id, &each.join("; "), None).unwrap();
    wait_until("the turn to end with five left going", || {
        let session = now();
        session.status == SessionStatus::Background && session.background_tasks.len() == 5
    });

    for file in &files {
        std::fs::write(file, "").unwrap();
    }

    wait_until("the chat to go idle with none listed", || {
        let session = now();
        session.status == SessionStatus::Idle && session.background_tasks.is_empty()
    });
}

#[test]
fn stopping_the_hub_with_work_in_the_background_interrupts_it() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let never = daemon.path("never");
    client.session_prompt(&session.id, &format!("background:{}", never.display()), None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Background);

    client.hub_shutdown().unwrap();
    let mut hub = daemon.hub.take().unwrap();
    wait_until("the hub to exit", || !matches!(hub.try_wait(), Ok(None)));
    daemon.start_hub();

    // The agent said it would carry on when its work finished, and that work went with it.
    let recovered = test_hub::listed_session(&daemon.client(), &session.id);
    assert_eq!(recovered.status, SessionStatus::Interrupted);
    assert!(recovered.background_tasks.is_empty());
}

/// The agent goes with its hub, as when the machine goes down. A hub that only crashed leaves the agent running with
/// its work.
#[test]
fn an_agent_gone_with_its_hub_with_work_in_the_background_is_interrupted() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, &format!("background:{}", daemon.path("never").display()), None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Background);
    let agent = started_pid(&read_all(&client, &session.id)).unwrap();
    drop(client);

    // Nothing the agent says on its way out is recorded, so the next hub finds it at work.
    daemon.kill_hub_and_workers();
    wait_until("the agent to stop", || !is_alive(agent));
    daemon.start_hub();

    let recovered = test_hub::listed_session(&daemon.client(), &session.id);
    assert_eq!(recovered.status, SessionStatus::Interrupted);
    assert!(recovered.background_tasks.is_empty(), "the agent took its work with it");
}

#[test]
fn an_agent_stopped_from_outside_with_work_in_the_background_is_interrupted() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, &format!("background:{}", daemon.path("never").display()), None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Background);
    let pid = started_pid(&read_all(&client, &session.id)).unwrap();

    assert_eq!(signal(pid, libc::SIGTERM), 0);

    // It stops its work and lists none left on the way out, which isn't that work finishing.
    wait_for_status(&client, &session.id, SessionStatus::Interrupted);
}
