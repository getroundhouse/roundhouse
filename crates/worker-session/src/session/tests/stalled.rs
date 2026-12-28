#![cfg(test)]
//! A session whose hub has stopped reading its stream.

use agents::REPLY_WAIT;
use serde_json::{Value, json};

use super::harness::{Chat, accepted, advance, item, says, started};
use crate::session::commands::STOP_WAIT;

/// A Stop should not wait for the agent to finish its flood.
const FAR_TOO_MANY: usize = 10_000;

/// A chat in its first turn, whose output the test reads later.
async fn talking(rules: &Value) -> Chat {
    let mut chat = Chat::unread(rules);
    chat.deliver("a", 1);
    chat.until("a accepted in one").await;
    chat
}

async fn stop_unread(chat: &mut Chat) -> Vec<String> {
    chat.hub.stop().unwrap();
    let mut read = chat.until("terminating, run 1").await;
    advance(STOP_WAIT).await;
    chat.stop_over_unread().await;
    read.extend(chat.until("stopped").await);
    read
}

/// How many numbered messages were read. None is missing or out of order.
pub(super) fn count(read: &[String]) -> usize {
    let said: Vec<_> = read.iter().filter_map(|fact| fact.strip_prefix("said ")).collect();
    assert_eq!(said, (0..said.len()).map(|n| n.to_string()).collect::<Vec<_>>());
    said.len()
}

fn exists(chat: &Chat, name: &str) -> bool {
    chat.room.path().join(name).exists()
}

#[tokio::test]
async fn a_stop_ends_an_agent_that_never_stops_talking() {
    let mut chat = talking(&json!([{"on":"turn/start","actions":[accepted("one"), started("one"), "flood"]}])).await;

    let read = stop_unread(&mut chat).await;
    assert!(!exists(&chat, "pid"), "the process has gone");
    assert!(count(&read) < FAR_TOO_MANY, "{} messages were kept", count(&read));
    assert_eq!(read[read.len() - 3..], ["run 1 exited as asked mid-turn", "idle, ready", "stopped"]);
}

async fn unanswered_steer() -> (Chat, Vec<String>) {
    let mut chat = talking(&json!([
        {"on":"turn/start","actions":[accepted("one"), started("one")]},
        {"on":"turn/steer","actions":["flood"]},
    ]))
    .await;
    chat.deliver("b", 2);
    let mut read = chat.until("said 0").await;
    advance(REPLY_WAIT).await;
    read.extend(chat.until("b unsettled").await);
    (chat, read)
}

#[tokio::test]
async fn a_stop_ends_an_agent_that_talks_instead_of_answering_a_steer() {
    let (mut chat, mut read) = unanswered_steer().await;
    chat.hub.stop().unwrap();
    chat.stop_over_unread().await;
    read.extend(chat.until("stopped").await);
    assert!(!exists(&chat, "pid"), "the process has gone");
    assert!(count(&read) < FAR_TOO_MANY, "{} messages were kept", count(&read));
    assert_eq!(read[read.len() - 4..], ["run 1 exited as asked mid-turn", "b unconfirmed", "idle, ready", "stopped"]);
}

#[tokio::test]
async fn an_answer_behind_a_burst_of_output_still_precedes_the_exit() {
    const MESSAGES: usize = 400;
    let mut answering: Vec<_> = (0..MESSAGES).map(|n| says("one", &n.to_string())).collect();
    let echo = item("one", &json!({"type":"userMessage","clientId":"b"}), true);
    answering.extend([echo, json!("account-ready"), json!("hold-while silent")]);
    let mut chat = talking(&json!([
        {"on":"turn/start","actions":[accepted("one"), started("one")]},
        {"on":"turn/steer","actions":answering},
    ]))
    .await;
    chat.hold("silent");
    chat.deliver("b", 2);
    waiting::task::wait("the agent to have said it all", || exists(&chat, "account-ready")).await;

    let read = stop_unread(&mut chat).await;
    assert_eq!(count(&read), MESSAGES);
    assert_eq!(read.iter().filter(|fact| fact.starts_with("b ")).collect::<Vec<_>>(), ["b accepted in one"]);
    assert_eq!(read[read.len() - 3..], ["run 1 exited as asked mid-turn", "idle, ready", "stopped"]);
}

#[tokio::test]
async fn closing_ends_the_agent_without_a_reader_and_leaves_what_it_said_to_be_read() {
    let (Chat { room, session, mut facts, .. }, mut read) = unanswered_steer().await;
    waiting::task::for_signal("the session to close unread", session.close()).await.unwrap();
    assert!(!room.path().join("pid").exists(), "the process has gone");
    while let Some(fact) = waiting::task::for_signal("the rest of the stream", facts.recv()).await {
        read.extend(super::harness::in_words(&fact));
    }
    assert!(count(&read) < FAR_TOO_MANY, "{} messages were kept", count(&read));
    assert_eq!(read[read.len() - 3..], ["run 1 exited as asked mid-turn", "b unconfirmed", "idle, ready"]);
}

#[tokio::test]
async fn a_stop_ends_a_start_that_failed_before_anyone_read_what_its_agent_said() {
    const MESSAGES: usize = 1500;
    let mut starting: Vec<_> = (0..MESSAGES).map(|n| says("one", &n.to_string())).collect();
    starting.extend([json!("account-ready"), json!("hold-while silent")]);
    let mut chat = Chat::unread(&json!([{"on":"thread/start","actions":starting}]));
    chat.hold("silent");
    chat.deliver("a", 1);
    waiting::task::wait("the agent to have said it all", || exists(&chat, "account-ready")).await;
    chat.hub.stop().unwrap();
    // As long as the adapter waits for the thread to start.
    advance(REPLY_WAIT).await;
    waiting::task::wait("the process to have gone", || !exists(&chat, "pid")).await;

    chat.stop_over_unread().await;
    let read = chat.until("stopped").await;
    assert_eq!(count(&read), MESSAGES);
    assert_eq!(read[read.len() - 3..], ["a failed to launch", "idle, ready", "stopped"]);
}

#[tokio::test]
async fn nothing_an_agent_said_is_lost_when_it_exits_by_itself_unread() {
    const MESSAGES: usize = 1500;
    let mut actions = vec![accepted("one"), started("one")];
    actions.extend((0..MESSAGES).map(|n| says("one", &n.to_string())));
    actions.push(json!("exit"));
    let mut chat = talking(&json!([{"on":"turn/start","actions":actions}])).await;

    waiting::task::wait("the adapter to have finished with it", || !exists(&chat, "pid")).await;

    assert_eq!(count(&chat.until("run 1 exited mid-turn").await), MESSAGES);
}
