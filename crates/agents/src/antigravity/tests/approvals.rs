#![cfg(test)]
use protocol::capability::Control;
use protocol::capability::approvals::{AfterDenial, Asks, Decision};
use protocol::capability::asking::QuestionAnswer;
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::Ended;
use protocol::capability::conversation::Start;
use protocol::event::{About, ContentBlock, Denied, EventBody, TurnOutcome};
use protocol::model::Seq;
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::handoff::until;
use super::harness::Harness;
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

fn permission_request(id: &str, call_id: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "session/request_permission",
        "params": {
            "sessionId": "session-1",
            "toolCall": {
                "toolCallId": call_id,
                "title": "Run command",
                "kind": "execute",
                "rawInput": {"CommandLine": "rm -f marker"}
            },
            "options": [
                {"optionId": "allow_once", "kind": "allow_once", "name": "Allow once"},
                {"optionId": "reject_once", "kind": "reject_once", "name": "Reject"}
            ]
        }
    })
}

fn command_tool_update(call_id: &str, status: &str, raw_output: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {
            "sessionId": "session-1",
            "update": {
                "sessionUpdate": "tool_call_update",
                "toolCallId": call_id,
                "kind": "execute",
                "status": status,
                "rawInput": {"CommandLine": "rm -f marker"},
                "rawOutput": raw_output
            }
        }
    })
}

fn elicitation_fixture() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": "elic-1",
        "method": "elicitation/create",
        "params": {
            "mode": "form",
            "message": "Clarify options",
            "requestedSchema": {
                "type": "object",
                "properties": {
                    "question_0": {
                        "type": "string",
                        "description": "Which target?",
                        "oneOf": [{"const": "1", "title": "1. Mac"}, {"const": "2", "title": "2. Linux"}]
                    },
                    "question_1": {
                        "type": "array",
                        "description": "Which extras?",
                        "items": {"anyOf": [{"const": "1", "title": "1. Docs"}, {"const": "2", "title": "2. Tests"}]}
                    },
                    "question_1_other": {"type": "string", "description": "Other answer"}
                }
            }
        }
    })
}

#[tokio::test]
async fn full_access_auto_allows_permission_requests_and_parses_command_envelope() {
    let script = json!([
        {"on": "session/prompt", "actions": [permission_request("perm-1", "call-1")]},
        {
            "on": "",
            "actions": [
                command_tool_update("call-1", "completed", "Command exited with code 0.\n\nCommand output:\ndone\n"),
                {"id": 6, "jsonrpc": "2.0", "result": {"stopReason": "end_turn"}}
            ]
        }
    ]);
    let mut full = Harness::new(&script, super::super::claims::full_access(), Start::New { conversation: None });
    let agent = full.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("clean up")).await.unwrap();
    let mut selected = None;
    let mut command_out = None;
    loop {
        if let AgentOutput::Event { body, raw, .. } = full.next().await {
            assert!(!matches!(body, EventBody::ApprovalRequested { .. }), "FullAccess must not ask");
            if let EventBody::AgentOther { kind, .. } = &body
                && kind == "test/request"
                && let Some(raw) = &raw
                && let Ok(val) = serde_json::from_str::<Value>(raw)
                && val["params"]["id"] == "perm-1"
                && val["params"].get("method").is_none()
            {
                selected = val["params"]["result"]["outcome"]["optionId"].as_str().map(str::to_owned);
            }
            if let EventBody::AgentUser { blocks, .. } = &body
                && let [ContentBlock::CallResult { output: CallOutput::Command(out), .. }] = blocks.as_slice()
            {
                command_out = Some(out.clone());
            }
            if matches!(body, EventBody::TurnEnded { outcome: TurnOutcome::Success, .. }) {
                break;
            }
        }
    }
    assert_eq!(selected.as_deref(), Some("allow_once"));
    let out = command_out.expect("expected command output");
    assert_eq!(out.output, "done\n");
    assert_eq!(out.exit_code, Some(0));
    assert_eq!(out.ended, Ended::Exited);
    agent.stop().await;
}

#[tokio::test]
async fn plan_mode_asks_permission_and_marks_denied_call_results() {
    let script = json!([
        {"on": "session/prompt", "actions": [permission_request("perm-2", "call-denied")]},
        {
            "on": "session/cancel",
            "actions": [
                command_tool_update("call-denied", "failed", "Permission rejected by user"),
                {"id": 6, "jsonrpc": "2.0", "result": {"stopReason": "cancelled"}}
            ]
        }
    ]);
    let mut plan = Harness::new(&script, super::super::claims::plan(), Start::New { conversation: None });
    let agent = plan.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("plan it")).await.unwrap();
    assert_eq!(until(&mut plan, "begin asking, not ready").await, ["idle, ready", "begin asking, not ready"]);
    let approval_id = loop {
        if let AgentOutput::Event { body: EventBody::ApprovalRequested { approval_id, request, about, .. }, .. } =
            plan.next().await
        {
            assert!(matches!(request.asks, Asks::Call { .. }));
            assert_eq!(about, About::Call("call-denied".into()), "the request names the call it would make");
            break approval_id;
        }
    };
    let deny = Decision::Deny { words: None, then: AfterDenial::Stop, keep: None };
    agent.control(&Control::Decide { approval: approval_id, decision: deny }).await.unwrap();

    let mut saw_denied = false;
    loop {
        if let AgentOutput::Event { body, .. } = plan.next().await {
            if let EventBody::AgentUser { blocks, .. } = &body
                && let [ContentBlock::CallResult { is_error, denied, .. }] = blocks.as_slice()
            {
                assert!(*is_error);
                assert_eq!(*denied, Some(Denied { said: None }));
                saw_denied = true;
            }
            if matches!(body, EventBody::TurnEnded { outcome: TurnOutcome::Cancelled, .. }) {
                break;
            }
        }
    }
    assert!(saw_denied, "rejected call result must carry Denied");
    assert_eq!(until(&mut plan, "idle, ready").await, ["idle, ready"]);
    agent.stop().await;
}

async fn elicitation_reply(decision: Decision) -> Value {
    let mut h = Harness::new(
        &json!([{"on": "session/prompt", "actions": [elicitation_fixture()]}]),
        super::super::claims::full_access(),
        Start::New { conversation: None },
    );
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("ask me")).await.unwrap();
    let approval_id = loop {
        if let AgentOutput::Event { body: EventBody::ApprovalRequested { approval_id, request, .. }, .. } =
            h.next().await
        {
            let Asks::Questions { questions } = &request.asks else { panic!("expected questions") };
            assert_eq!(questions.len(), 2);
            break approval_id;
        }
    };
    agent.control(&Control::Decide { approval: approval_id, decision }).await.unwrap();
    let reply = h.reply_to(&json!("elic-1")).await;
    agent.stop().await;
    reply
}

#[tokio::test]
async fn elicitation_questions_round_trip_answers() {
    let decision = Decision::Answer {
        answers: vec![
            QuestionAnswer { picked: vec![1], typed: None },
            QuestionAnswer { picked: vec![0, 1], typed: Some("Benchmarks".into()) },
        ],
    };

    let reply = elicitation_reply(decision).await;

    assert_eq!(reply["result"]["action"], "accept");
    assert_eq!(reply["result"]["content"]["question_0"], "2");
    assert_eq!(reply["result"]["content"]["question_1"], json!(["1", "2"]));
    assert_eq!(reply["result"]["content"]["question_1_other"], "Benchmarks");
}

/// Declining is how ACP says the person chose not to answer, rather than cancelling.
#[tokio::test]
async fn elicitation_questions_the_person_chose_not_to_answer_are_declined() {
    let skipped = Decision::Answer { answers: vec![QuestionAnswer::default(), QuestionAnswer::default()] };

    let reply = elicitation_reply(skipped).await;

    assert_eq!(reply["result"], json!({"action": "decline"}));
}
