#![cfg(test)]
use protocol::capability::Control;
use protocol::capability::conversation::Start;
use protocol::capability::settings::{Effort, Settings};
use protocol::event::EventBody;
use protocol::model::{AgentConversationId, Seq};
use protocol::prompt::Prompt;
use serde_json::json;

use super::harness::Harness;
use crate::antigravity::state::Ending;
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

#[tokio::test]
async fn stale_config_option_update_from_set_mode_preserves_model_and_effort_choices() {
    let mut h = Harness::new(
        &json!([
            {
                "on": "session/set_config_option",
                "at": 1,
                "actions": [
                    {
                        "result": {
                            "configOptions": [
                                {"id": "model", "currentValue": "gemini-4-neon", "options": [{"value": "gemini-4-neon", "name": "Gemini 4 Neon"}]},
                                {"id": "thought_level", "currentValue": "high", "options": [{"value": "low", "name": "Low"}, {"value": "medium", "name": "Medium"}, {"value": "high", "name": "High"}, {"value": "xhigh", "name": "XHigh"}]}
                            ]
                        }
                    },
                    {
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {
                            "sessionId": "session-1",
                            "update": {
                                "sessionUpdate": "config_option_update",
                                "configOptions": [
                                    {"id": "model", "currentValue": "gemini-3.1-pro", "options": [{"value": "gemini-3.1-pro", "name": "Gemini 3.1 Pro"}]},
                                    {"id": "thought_level", "currentValue": "low", "options": [{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}]}
                                ]
                            }
                        }
                    }
                ]
            }
        ]),
        super::super::claims::plan(),
        Start::New { conversation: None },
    );
    let agent = h.started().await;
    let init_model = loop {
        if let AgentOutput::Event { body: EventBody::AgentInit { model, .. }, .. } = h.next().await {
            break model;
        }
    };
    assert_eq!(init_model.as_deref(), Some("gemini-4-neon"));
    agent
        .control(&Control::Change(Settings { effort: Some(Effort::Medium), ..Settings::default() }))
        .await
        .expect("stale gemini-3.1-pro config_option_update must not hide medium effort on gemini-4-neon");
    agent.stop().await;
}

fn failed_to_read(conversation: &str) -> serde_json::Value {
    json!({"code": -32603, "message": format!("Failed to read session {conversation}; retry, or load it with session/load")})
}

#[tokio::test]
async fn resuming_a_conversation_whose_file_is_gone_falls_back_to_session_new() {
    let history = vec![protocol::capability::conversation::HistoryItem::User { text: "plan".into() }];
    let mut h = Harness::new(
        &json!([
            {"on": "session/resume", "actions": [{"error": failed_to_read("missing-id")}]},
            {"on": "session/prompt", "actions": [{"result": {"stopReason": "end_turn"}}]},
            {"on": "session/new", "actions": [{"result": {"sessionId": "fresh-session", "configOptions": []}}]}
        ]),
        super::super::claims::full_access(),
        Start::Resume { conversation: AgentConversationId::from("missing-id"), history },
    );
    let agent = h.started().await;
    let resume = h.request("session/resume").await;
    assert_eq!(resume["params"]["sessionId"], "missing-id");
    let fresh = h.request("session/new").await;
    assert_eq!(fresh["params"]["_meta"]["antigravity"]["systemPrompt"]["append"], "Roundhouse instructions");
    loop {
        if let AgentOutput::Event { body: EventBody::AgentInit { agent_conversation_id, recovered, .. }, .. } =
            h.next().await
        {
            assert!(recovered);
            assert_eq!(agent_conversation_id, Some(AgentConversationId::from("fresh-session")));
            break;
        }
    }
    agent.prompt(Seq::FIRST, &Prompt::new("implement")).await.unwrap();
    let first = h.request("session/prompt").await;
    let blocks = &first["params"]["prompt"];
    assert!(blocks[0]["text"].as_str().unwrap().contains("User: plan\nEnd of history."));
    assert_eq!(blocks[1]["text"], "implement");
    agent.stop().await;
}

#[tokio::test]
async fn a_conversation_agy_cant_read_but_still_has_is_kept_rather_than_started_again() {
    let mut h = Harness::keeping(
        &json!([
            {"on": "session/resume", "actions": [{"error": failed_to_read("kept-id")}]},
            {"on": "session/new", "actions": [{"result": {"sessionId": "fresh-session", "configOptions": []}}]}
        ]),
        super::super::claims::full_access(),
        Start::Resume { conversation: AgentConversationId::from("kept-id"), history: Vec::new() },
        "kept-id",
    );

    let refused = h.refused().await;

    assert!(matches!(refused, crate::AgentError::Failed(_)), "{refused:?}");
    let asked = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    assert!(asked.contains("session/resume") && !asked.contains("session/new"), "{asked}");
}

#[tokio::test]
async fn a_resume_that_fails_for_another_reason_fails_the_launch_even_with_the_conversations_file_gone() {
    let mut h = Harness::new(
        &json!([
            {"on": "session/resume", "actions": [{"error": {"code": -32603, "message": "Model provider unavailable"}}]},
            {"on": "session/new", "actions": [{"result": {"sessionId": "fresh-session", "configOptions": []}}]}
        ]),
        super::super::claims::full_access(),
        Start::Resume { conversation: AgentConversationId::from("gone-id"), history: Vec::new() },
    );

    let refused = h.refused().await;

    assert!(matches!(refused, crate::AgentError::Failed(_)), "{refused:?}");
    let asked = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    assert!(asked.contains("session/resume") && !asked.contains("session/new"), "{asked}");
}

#[tokio::test]
async fn an_interrupt_while_the_turn_is_recorded_as_ended_waits_for_it_rather_than_ending_it_again() {
    let mut h = Harness::new(&json!([]), super::super::claims::full_access(), Start::New { conversation: None });
    let agent = h.started().await;
    // Where the reader leaves a turn whose last prompt has finished, while its end is recorded. Nothing in the adapter
    // can be held there, so the test puts it there.
    agent.shared.state.lock().ending = Ending::Recording;
    let watching = agent.shared.turn_done.receiver_count();

    let interrupting = tokio::spawn({
        let agent = agent.clone();
        async move { agent.cancel().await }
    });
    // Until the interrupt waits on the count of ends, or has finished without waiting.
    let failure = "the interrupt neither waited on the count of ends nor finished";
    waiting::task::wait(failure, || interrupting.is_finished() || agent.shared.turn_done.receiver_count() != watching)
        .await;
    assert!(!interrupting.is_finished(), "the interrupt waits for the end");
    agent.shared.count_end(&mut agent.shared.state.lock(), Ending::Not);
    waiting::task::for_signal("the interrupt to finish once the turn's end was counted", interrupting)
        .await
        .unwrap()
        .unwrap();

    while let Ok(output) = h.rx.try_recv() {
        if let AgentOutput::Event { body: EventBody::TurnEnded { outcome, .. }, .. } = output {
            panic!("the interrupt ended the turn again, as {outcome:?}");
        }
    }
    let asked = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    assert!(!asked.contains("session/cancel"), "{asked}");
    agent.stop().await;
}
