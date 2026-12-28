#![cfg(test)]
use protocol::model::RunId;
use protocol::worker::sessions::StopRequest;
use serde_json::json;

use super::harness::{Chat, accepted, advance, ended, interruptible, item, says, started, steered};

#[tokio::test]
async fn a_stop_waits_behind_an_admitted_prompt_while_the_agents_output_goes_on() {
    let mut chat = Chat::new(&json!([
        {"on":"turn/start","actions":[accepted("one"), started("one")]},
        {"on":"turn/steer","actions":[
            "hold-while first", says("one", "still working"), "hold-while second", steered("one")
        ]},
        interruptible("one"),
    ]))
    .await;
    chat.hold("first");
    chat.hold("second");
    chat.deliver("a", 1);
    chat.until("a accepted in one").await;
    chat.deliver("b", 2);
    chat.hub.stop().unwrap();

    chat.release("first");
    assert_eq!(chat.until("said still working").await, ["said still working"]);
    assert!(!chat.asked().contains(&"turn/interrupt".to_owned()), "the stop hasn't begun");

    chat.release("second");
    let read = chat.until("stopped").await;
    assert_eq!(
        read,
        ["b accepted in one", "terminating, run 1", "one ended: Cancelled", "idle, ready, run 1", "stopped"]
    );
}

#[tokio::test]
async fn a_stop_during_launch_ends_the_turn_it_opened_and_keeps_the_agent_for_the_next_prompt() {
    let mut chat = Chat::new(&json!([
        {"on":"thread/start","actions":["hold-while launching", {"result":{"thread":{"id":"thread"}}}]},
        {"on":"turn/start","at":1,"actions":[accepted("one"), started("one")]},
        {"on":"turn/start","at":2,"actions":[accepted("two"), started("two")]},
        interruptible("one"),
    ]))
    .await;
    chat.hold("launching");
    chat.deliver("a", 1);
    chat.until("starting, run 1 launching").await;

    chat.hub.stop().unwrap();
    chat.release("launching");

    assert_eq!(
        chat.until("stopped").await,
        [
            "starting, run 1",
            "running one, ready, run 1",
            "a accepted in one",
            "terminating, run 1",
            "one ended: Cancelled",
            "idle, ready, run 1",
            "stopped"
        ]
    );

    chat.deliver("b", 2);

    assert_eq!(chat.until("b accepted in two").await, ["running two, ready, run 1", "b accepted in two"]);
    assert_eq!(chat.asked(), ["thread/start", "turn/start", "turn/interrupt", "turn/start"]);
}

#[tokio::test]
async fn a_stop_before_anything_was_delivered_starts_nothing() {
    let mut chat = Chat::new(&json!([])).await;

    chat.hub.stop().unwrap();

    assert_eq!(chat.until("stopped").await, ["stopped"]);
    assert!(chat.asked().is_empty());
}

/// Codex leaves its process for the next turn, so a stop can't leave the agent running.
fn background_command() -> serde_json::Value {
    let command = json!({"type":"commandExecution","id":"serve","command":"serve","cwd":".","commandActions":[],
        "status":"inProgress","processId":"7","aggregatedOutput":null,"exitCode":null});
    item("one", &command, false)
}

#[tokio::test]
async fn a_command_left_by_an_earlier_turn_is_ended_with_its_agent_before_the_session_is_stopped() {
    let mut actions = vec![
        accepted("one"),
        started("one"),
        background_command(),
        ended("one", "completed"),
        json!("hold-while quiet"),
    ];
    actions.extend((0..3000).map(|n| says("one", &n.to_string())));
    let mut chat = Chat::new(&json!([{"on":"turn/start","actions":actions}])).await;
    chat.hold("quiet");
    chat.deliver("a", 1);
    chat.until("idle, ready, run 1, 1 in the background").await;
    chat.hub.request_stop(StopRequest::IfIdle(RunId::new(1))).unwrap();
    assert_eq!(chat.until("run 1 Busy").await, ["run 1 Busy"]);

    chat.release("quiet");
    let mut read = chat.until("said 0").await;
    chat.hub.stop().unwrap();
    chat.stop_over_unread().await;
    assert!(!chat.room.path().join("pid").exists(), "the process has gone");
    read.extend(chat.until("stopped").await);
    assert!(super::stalled::count(&read) > 0);
    read.retain(|line| !line.starts_with("said "));
    assert_eq!(read, ["terminating, run 1, 1 in the background", "run 1 exited as asked", "idle, ready", "stopped"]);

    chat.deliver("b", 2);
    chat.until("starting, run 2 launching").await;
}

#[tokio::test]
async fn a_stop_ends_an_agent_that_stopped_reading_in_the_turn_it_was_given() {
    // The refusal repeats this, so it's more than any pipe holds, and stands for as many small ones.
    let unread = json!({"id":"x".repeat(4 << 20),"method":"thread/unheard-of","params":{"threadId":"thread"}});
    let goal = json!({"method":"thread/goal/updated","params":{"threadId":"thread","turnId":"one","goal":{
        "threadId":"thread","createdAt":1,"objective":"finish","status":"active","tokenBudget":null,"tokensUsed":0,
        "timeUsedSeconds":0}}});
    let mut chat = Chat::new(&json!([{"on":"turn/start","actions":[
        accepted("one"), started("one"), goal, unread, "begin-next", "hold-while reading"
    ]}]))
    .await;
    chat.hold("reading");
    chat.deliver("a", 1);
    chat.until("a accepted in one").await;
    waiting::task::wait("the input to be blocked", || chat.room.path().join("next-begun").exists()).await;
    chat.hub.stop().unwrap();
    assert_eq!(chat.until("terminating, run 1").await, ["terminating, run 1"]);

    advance(crate::session::commands::STOP_WAIT).await;

    assert_eq!(chat.until("stopped").await, ["run 1 exited as asked mid-turn", "idle, ready", "stopped"]);
    assert!(!chat.room.path().join("pid").exists(), "the process has gone");
    assert_eq!(chat.asked(), ["thread/start", "turn/start"]);
}
