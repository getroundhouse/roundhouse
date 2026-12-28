#![cfg(test)]
use std::sync::Arc;

use protocol::capability::settings::{Effort, Speed};
use protocol::model::{AgentKind, ModelName};
use protocol::prompt::{ModelSelection, Prompt};
use serde_json::{Value, json};

use crate::antigravity::running::AntigravityProcess;
use crate::antigravity::tests::harness::{Harness, append_transcript, update};
use crate::{AgentOptions, Handoff};

pub(super) fn launched() -> ModelSelection {
    let model = ModelName::named("gemini-4-neon");
    ModelSelection { agent: AgentKind::Antigravity, model, effort: Effort::High, speed: Speed::Standard }
}

pub(super) fn prompt(id: &str) -> Handoff {
    Handoff { id: id.into(), prompt: Prompt::new(id), context: None }
}

/// What the run reports up to and including `last`.
pub(super) async fn until(h: &mut Harness, last: &str) -> Vec<String> {
    crate::testing::heard(&mut h.rx, &launched(), last).await
}

pub(super) async fn open(rules: &Value) -> (Harness, Arc<AntigravityProcess>) {
    let mut h = Harness::with_options(rules, AgentOptions::default());
    let agent = h.started().await;
    until(&mut h, "idle, ready").await;
    (h, agent)
}

/// `agy` recording that it took a prompt.
pub(super) fn record(h: &Harness, step: u64) {
    let input = json!({"step_index": step, "source": "USER_EXPLICIT", "type": "USER_INPUT", "status": "DONE"});
    append_transcript(h.room.path(), &[input]);
}

pub(super) fn requests(h: &Harness) -> Vec<Value> {
    let requests = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    requests.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// The text of each block of each prompt `agy` was sent.
pub(super) fn prompted(h: &Harness) -> Vec<Vec<String>> {
    let sent = requests(h).into_iter().filter(|request| request["method"] == "session/prompt");
    let text = |block: &Value| block["text"].as_str().unwrap().to_owned();
    sent.map(|request| request["params"]["prompt"].as_array().unwrap().iter().map(text).collect()).collect()
}

pub(super) fn chunk(step: u64, text: &str) -> Value {
    update(&json!({"sessionUpdate": "agent_message_chunk", "messageId": format!("step-{step}"),
        "content": {"type": "text", "text": text}}))
}

pub(super) fn end() -> Value {
    json!({"result": {"stopReason": "end_turn"}})
}

/// The answer to a prompt that isn't the last `agy` was sent. The first has the ID 6.
pub(super) fn answer(id: u64, stop_reason: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": stop_reason}})
}

pub(super) fn refusal(code: i64, message: &str) -> Value {
    json!({"error": {"code": code, "message": message}})
}
