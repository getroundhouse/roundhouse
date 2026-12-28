#![cfg(test)]
use std::sync::Arc;

use protocol::capability::settings::{Effort, Speed};
use protocol::model::ModelName;
use protocol::prompt::{ModelSelection, Prompt};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::codex::running::CodexProcess;
use crate::codex::tests::harness::Harness;
use crate::codex::tests::script::{item, message, turn};
pub(super) use crate::testing::codex_selection as launched;
use crate::{AgentOutput, Handoff};

/// Unlike what the harness launches in all a prompt can choose.
pub(super) fn others() -> ModelSelection {
    ModelSelection { model: ModelName::named("gpt-6-sol"), effort: Effort::High, speed: Speed::Fast, ..launched() }
}

pub(super) fn with(selection: &ModelSelection, id: &str) -> Handoff {
    let mut handoff = prompt(id);
    handoff.prompt = handoff.prompt.with_selection(selection.clone());
    handoff
}

pub(super) fn prompt(id: &str) -> Handoff {
    Handoff { id: id.into(), prompt: Prompt::new(id), context: None }
}

pub(super) fn accepted(turn: &str) -> Value {
    json!({"result":{"turn":{"id":turn}}})
}

pub(super) fn steered(turn: &str) -> Value {
    json!({"result":{"turnId":turn}})
}

pub(super) fn refusal(code: i64, message: &str) -> Value {
    json!({"error":{"code":code,"message":message}})
}

pub(super) fn started(id: &str) -> Value {
    turn("thread", id, "inProgress")
}

pub(super) fn ended(id: &str) -> Value {
    turn("thread", id, "completed")
}

/// Codex recording a prompt in the conversation, by the ID it was sent with.
pub(super) fn echo(turn: &str, prompt: &str) -> Value {
    item("thread", turn, json!({"type":"userMessage","clientId":prompt}), true)
}

/// All of a turn once it has started, with an answer that's counted.
pub(super) fn answers_and_ends(turn: &str) -> [Value; 3] {
    let tokens = json!({"inputTokens":1,"cachedInputTokens":0,"outputTokens":1,"totalTokens":2});
    let used = json!({"method":"thread/tokenUsage/updated","params":{"threadId":"thread","turnId":turn,
        "tokenUsage":{"last":tokens,"total":tokens}}});
    [message("thread", turn, "Hello"), used, ended(turn)]
}

pub(super) fn final_answer(turn: &str, done: bool) -> Value {
    let answer = json!({"type":"agentMessage","id":"answer","text":if done {"Done"} else {""},"phase":"final_answer"});
    item("thread", turn, answer, done)
}

/// Everything reported up to and including `last`.
pub(super) async fn until(h: &mut Harness, last: &str) -> Vec<String> {
    heard(&mut h.rx, last).await
}

pub(in crate::codex::tests) async fn heard(output: &mut mpsc::Receiver<AgentOutput>, last: &str) -> Vec<String> {
    crate::testing::heard(output, &launched(), last).await
}

pub(super) async fn open(rules: &Value) -> (Harness, Arc<CodexProcess>) {
    let mut h = Harness::new(rules);
    let agent = h.started().await;
    until(&mut h, "idle, ready").await;
    (h, agent)
}

pub(super) fn requests(h: &Harness) -> Vec<Value> {
    let requests = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    requests.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// The methods of each request to start or steer a turn.
pub(super) fn asked(h: &Harness) -> Vec<String> {
    let methods = requests(h).into_iter().filter_map(|request| request["method"].as_str().map(str::to_owned));
    methods.filter(|method| ["turn/start", "turn/steer"].contains(&method.as_str())).collect()
}
