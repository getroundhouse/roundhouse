use protocol::event::EventBody;
use protocol::model::Seq;
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::harness::Harness;
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

pub(super) fn turn(thread: &str, id: &str, status: &str) -> Value {
    json!({"method":if status == "inProgress" {"turn/started"} else {"turn/completed"},
        "params":{"threadId":thread,"turn":{"id":id,"status":status}}})
}

pub(super) fn item(thread: &str, turn: &str, item: Value, done: bool) -> Value {
    let mut value = json!({"method":if done {"item/completed"} else {"item/started"},
        "params":{"threadId":thread,"turnId":turn}});
    value["params"]["item"] = item;
    value
}

pub(super) fn message(thread: &str, turn: &str, text: &str) -> Value {
    item(thread, turn, json!({"type":"agentMessage","id":format!("message-{thread}-{turn}"),"text":text}), true)
}

pub(super) fn command(thread: &str, turn: &str, call: &str, done: bool) -> Value {
    item(
        thread,
        turn,
        json!({"type":"commandExecution","id":call,"command":"echo hello","cwd":".",
        "commandActions":[],"status":if done {"completed"} else {"inProgress"},
        "aggregatedOutput":if done {Some("hello")} else {None},"exitCode":if done {Some(0)} else {None}}),
        done,
    )
}

pub(super) fn terminal(thread: &str, turn: &str, call: &str, process: &str) -> Value {
    let mut start = command(thread, turn, call, false);
    start["params"]["item"]["processId"] = json!(process);
    start
}

/// Where `actions` don't take the prompt, it's taken just after the root turn starts, so no test sees it dropped.
pub(super) async fn play(mut actions: Vec<Value>) -> Vec<AgentOutput> {
    assert_eq!(actions.first(), Some(&turn("thread", "root-turn", "inProgress")), "the root turn starts first");
    let taken = item("thread", "root-turn", json!({"type":"userMessage"}), true);
    if !actions.contains(&taken) {
        actions.insert(1, taken);
    }
    actions.insert(0, json!({"result":{"turn":{"id":"root-turn"}}}));
    actions.push(json!({"method":"test/finished","params":{}}));
    let mut h = Harness::new(&json!([{"on":"turn/start","actions":actions}]));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("Delegate some work")).await.unwrap();
    let mut output = Vec::new();
    loop {
        let next = h.next().await;
        if matches!(&next, AgentOutput::Event {body:EventBody::AgentOther {kind,..},..} if kind == "test/finished") {
            break;
        }
        output.push(next);
    }
    agent.stop().await;
    output
}

pub(super) fn bodies(output: &[AgentOutput]) -> Vec<&EventBody> {
    output.iter().filter_map(|out| if let AgentOutput::Event { body, .. } = out { Some(body) } else { None }).collect()
}

pub(super) fn others(output: &[AgentOutput]) -> Vec<&str> {
    bodies(output)
        .into_iter()
        .filter_map(|body| {
            let EventBody::AgentOther { kind, .. } = body else { return None };
            (kind != "test/request").then_some(kind.as_str())
        })
        .collect()
}
