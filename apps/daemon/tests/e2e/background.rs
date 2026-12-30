//! What the chat makes of the adapter's lists is tested in `worker_execution::chat::tests::background`, and what
//! the hub makes of an exit or a lost worker in `scheduling::tests::{letting_go, recovering}`.

#![cfg(test)]

use protocol::client::chat_controls::ChatStatus;
use protocol::event::{EventBody, TaskKind};

use crate::support::{
    TestDaemon, assistant_text, signal, started_pid, wait_for_background, wait_for_status, wait_until,
};

#[test]
fn work_left_in_the_background_keeps_the_agent_at_work_until_it_finishes() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let done = daemon.path("done");
    client.chat_prompt(&chat.id, &format!("background:{}; say:started", done.display()), None).unwrap();
    wait_for_background(&client, &chat.id);

    // An update waits on it, what it said is a reply, and its record says what's running.
    assert_eq!(client.hub_status().unwrap().running_chats, 1);
    let waiting = test_hub::chat_meta(&client, &chat.id).reading.reply_seq;
    assert!(waiting > protocol::model::Seq::default());
    let described: Vec<_> =
        test_hub::background(&client, &chat.id).tasks.into_iter().map(|t| (t.description, t.kind)).collect();
    assert_eq!(described, [(Some(format!("Wait for {}", done.display())), TaskKind::Command)]);

    // The turn it starts by itself begins with no state event, and is a turn all the same, with its own reply.
    std::fs::write(&done, "").unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 2);
    assert!(assistant_text(&events).ends_with(&format!("finished {}", done.display())), "{}", assistant_text(&events));
    assert!(events.iter().any(|e| matches!(&e.body, EventBody::AgentTasks { tasks, .. } if tasks.is_empty())));
    let finished = test_hub::chat_meta(&client, &chat.id).reading.reply_seq;
    assert!(finished > waiting, "{finished} after {waiting}");
    let activity = test_hub::listed_chat(&client, &chat.id).activity;
    assert_eq!(activity.status, ChatStatus::Idle);
    assert!(!activity.has_tasks);
    assert!(test_hub::background(&client, &chat.id).tasks.is_empty());
    // The chat is idle in the store before the hub updates its count from the live chat.
    wait_until("the hub to count no running chats", || client.hub_status().unwrap().running_chats == 0);
}

/// Each list the agent writes is the whole list, so the last one is empty. Only a run of the fake agent, whose tasks
/// each end on a separate thread, shows that its last list is the list as it is.
#[test]
fn several_tasks_ending_together_leave_the_chat_idle_with_none_listed() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let files = Vec::from_fn(5, |at| daemon.path(&format!("done-{at}")));
    let each: Vec<_> = files.iter().map(|file| format!("background:{}", file.display())).collect();
    let now = || test_hub::listed_chat(&client, &chat.id).activity;
    client.chat_prompt(&chat.id, &each.join("; "), None).unwrap();
    wait_until("the turn to end with five left going", || {
        let activity = now();
        activity.status == ChatStatus::Idle
            && activity.has_tasks
            && test_hub::background(&client, &chat.id).tasks.len() == 5
    });

    for file in &files {
        std::fs::write(file, "").unwrap();
    }

    wait_until("the chat to go idle with none listed", || {
        let activity = now();
        activity.status == ChatStatus::Idle
            && !activity.has_tasks
            && test_hub::background(&client, &chat.id).tasks.is_empty()
    });
}

#[test]
fn stopping_the_hub_with_work_in_the_background_interrupts_it() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let never = daemon.path("never");
    client.chat_prompt(&chat.id, &format!("background:{}", never.display()), None).unwrap();
    wait_for_background(&client, &chat.id);

    client.hub_shutdown().unwrap();
    let mut hub = daemon.hub.take().unwrap();
    wait_until("the hub to exit", || !matches!(hub.try_wait(), Ok(None)));
    daemon.start_hub();

    // The agent said it would carry on when its work finished, and that work went with it.
    let recovered = test_hub::listed_chat(&daemon.client(), &chat.id);
    assert_eq!(recovered.activity.status, ChatStatus::Failed);
    assert!(!recovered.activity.has_tasks);
}

#[test]
fn an_agent_stopped_from_outside_with_work_in_the_background_is_interrupted() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    client.chat_prompt(&chat.id, &format!("background:{}", daemon.path("never").display()), None).unwrap();
    wait_for_background(&client, &chat.id);
    let pid = started_pid(&daemon.events(&chat.id)).unwrap();

    assert_eq!(signal(pid, libc::SIGTERM), 0);

    // It stops its work and lists none left on the way out, which isn't that work finishing.
    wait_for_status(&client, &chat.id, &ChatStatus::Failed);
}
