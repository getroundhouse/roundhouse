#![cfg(test)]
use protocol::capability::Control;
use protocol::capability::conversation::Start;
use protocol::capability::settings::{Effort, Settings};
use protocol::event::{AgentRunState, EventBody, NoticeLevel, TurnOutcome};
use protocol::model::{AgentSessionId, Seq};
use protocol::prompt::Prompt;
use serde_json::json;

use super::harness::Harness;
use crate::antigravity::state::Ending;
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

#[tokio::test]
async fn async_error_on_last_prompt_keeps_it_taken_ends_turn_with_error_and_keeps_process_alive() {
    let mut h = Harness::new(
        &json!([
            {
                "on": "session/prompt",
                "at": 1,
                "actions": [{"error": {"code": -32603, "message": "upstream quota exceeded"}}]
            },
            {
                "on": "session/prompt",
                "at": 2,
                "actions": [
                    {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "session-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "recovered"}}}},
                    {"result": {"stopReason": "end_turn"}}
                ]
            }
        ]),
        super::super::claims::full_access(),
        Start::New { conversation: None },
    );
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();

    let mut taken = Vec::new();
    let mut dropped = Vec::new();
    let mut errors = Vec::new();
    loop {
        if let AgentOutput::Event { body, .. } = h.next().await {
            if let EventBody::PromptTaken { prompt } = body {
                taken.push(prompt);
            } else if let EventBody::PromptDropped { prompt } = body {
                dropped.push(prompt);
            } else if let EventBody::TurnEnded { outcome: TurnOutcome::Error, errors: e, .. } = body {
                errors = e;
            } else if matches!(body, EventBody::AgentState { state: AgentRunState::Idle }) && !errors.is_empty() {
                break;
            }
        }
    }
    assert_eq!(taken, [Seq::FIRST]);
    assert!(dropped.is_empty(), "idle prompt written to agy must not also be dropped: {dropped:?}");
    assert!(errors.iter().any(|e| e.contains("upstream quota exceeded")), "{errors:?}");

    agent.prompt(Seq::new(2), &Prompt::new("retry")).await.unwrap();
    loop {
        if let AgentOutput::Event { body: EventBody::TurnEnded { outcome, result, .. }, .. } = h.next().await {
            assert_eq!(outcome, TurnOutcome::Success);
            assert_eq!(result.as_deref(), Some("recovered"));
            break;
        }
    }
    agent.stop().await;
}

#[tokio::test]
async fn mid_turn_steer_superseded_ok_completes_once_after_steer_finishes() {
    let mut h = Harness::new(
        &json!([
            {
                "on": "session/prompt",
                "at": 1,
                "actions": [
                    {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "session-1", "update": {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "thinking"}}}}
                ]
            },
            {
                "on": "session/prompt",
                "at": 2,
                "actions": [
                    {"id": 6, "jsonrpc": "2.0", "result": {"stopReason": "end_turn"}},
                    {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "session-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "steered reply"}}}},
                    {"id": 7, "jsonrpc": "2.0", "result": {"stopReason": "end_turn"}}
                ]
            }
        ]),
        super::super::claims::full_access(),
        Start::New { conversation: None },
    );
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();
    let mut taken = Vec::new();
    loop {
        if let AgentOutput::Event { body: EventBody::PromptTaken { prompt }, .. } = h.next().await {
            taken.push(prompt);
            break;
        }
    }
    agent.prompt(Seq::new(2), &Prompt::new("steer")).await.unwrap();

    let mut endings = Vec::new();
    let mut dropped = Vec::new();
    loop {
        if let AgentOutput::Event { body, .. } = h.next().await {
            if let EventBody::PromptTaken { prompt } = body {
                taken.push(prompt);
            } else if let EventBody::PromptDropped { prompt } = body {
                dropped.push(prompt);
            } else if let EventBody::TurnEnded { outcome, result, .. } = body {
                endings.push((outcome, result));
                break;
            }
        }
    }
    agent.stop().await;
    while let Some(output) = h.rx.recv().await {
        if let AgentOutput::Event { body: EventBody::TurnEnded { outcome, result, .. }, .. } = output {
            endings.push((outcome, result));
        }
    }
    assert_eq!(taken, [Seq::FIRST, Seq::new(2)]);
    assert!(dropped.is_empty());
    assert_eq!(endings, vec![(TurnOutcome::Success, Some("steered reply".into()))]);
}

#[tokio::test]
async fn cancelling_idle_prompt_and_untaken_steer_keeps_first_taken_and_drops_steer() {
    let mut h = Harness::new(
        &json!([
            {"on": "session/prompt", "at": 1, "actions": []},
            {"on": "session/prompt", "at": 2, "actions": []},
            {
                "on": "session/cancel",
                "actions": [
                    {"id": 6, "jsonrpc": "2.0", "result": {"stopReason": "end_turn"}},
                    {"id": 7, "jsonrpc": "2.0", "result": {"stopReason": "cancelled"}}
                ]
            }
        ]),
        super::super::claims::full_access(),
        Start::New { conversation: None },
    );
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();
    agent.prompt(Seq::new(2), &Prompt::new("second")).await.unwrap();
    let mut taken = Vec::new();
    let mut prompts_seen = 0;
    while prompts_seen < 2 {
        if let AgentOutput::Event { body, raw, .. } = h.next().await {
            if let EventBody::PromptTaken { prompt } = body {
                taken.push(prompt);
            } else if let EventBody::AgentOther { kind, .. } = body
                && kind == "test/request"
                && let Some(raw) = raw
            {
                let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
                if value["params"]["method"] == "session/prompt" {
                    prompts_seen += 1;
                }
            }
        }
    }
    agent.cancel().await.unwrap();

    let mut dropped = Vec::new();
    loop {
        if let AgentOutput::Event { body, .. } = h.next().await {
            if let EventBody::PromptTaken { prompt } = body {
                taken.push(prompt);
            } else if let EventBody::PromptDropped { prompt } = body {
                dropped.push(prompt);
            } else if matches!(body, EventBody::TurnEnded { outcome: TurnOutcome::Cancelled, .. }) {
                break;
            }
        }
    }
    agent.stop().await;
    assert_eq!(taken, [Seq::FIRST], "idle prompt is taken on write; cancelled steer is not: {taken:?}");
    assert_eq!(dropped, [Seq::new(2)]);
}

#[tokio::test]
async fn mid_turn_steer_error_drops_only_the_steer_and_keeps_original_turn_alive() {
    let mut h = Harness::new(
        &json!([
            {
                "on": "session/prompt",
                "at": 1,
                "actions": [
                    {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "session-1", "update": {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "thinking"}}}}
                ]
            },
            {
                "on": "session/prompt",
                "at": 2,
                "actions": [
                    {"id": 7, "jsonrpc": "2.0", "error": {"code": -32602, "message": "invalid steer payload"}},
                    {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "session-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "original finished"}}}},
                    {"id": 6, "jsonrpc": "2.0", "result": {"stopReason": "end_turn"}}
                ]
            }
        ]),
        super::super::claims::full_access(),
        Start::New { conversation: None },
    );
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();
    loop {
        if matches!(h.next().await, AgentOutput::Event { body: EventBody::PromptTaken { prompt }, .. } if prompt == Seq::FIRST)
        {
            break;
        }
    }
    agent.prompt(Seq::new(2), &Prompt::new("steer")).await.unwrap();

    let mut dropped = Vec::new();
    let mut notices = Vec::new();
    let final_end = loop {
        if let AgentOutput::Event { body, .. } = h.next().await {
            if let EventBody::PromptDropped { prompt } = body {
                dropped.push(prompt);
            } else if let EventBody::Notice { level: NoticeLevel::Error, message, .. } = body {
                notices.push(message);
            } else if let EventBody::TurnEnded { outcome, result, .. } = body {
                break (outcome, result);
            }
        }
    };
    agent.stop().await;
    assert_eq!(dropped, [Seq::new(2)]);
    assert!(notices.iter().any(|m| m.contains("invalid steer payload")), "{notices:?}");
    assert_eq!(final_end, (TurnOutcome::Success, Some("original finished".into())));
}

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
    let history = crate::HistoryRequest::new(async {
        let items = vec![protocol::capability::conversation::HistoryItem::User { text: "plan".into() }];
        Ok(protocol::worker::RecentHistory { items })
    });
    let mut h = Harness::with_history(
        &json!([
            {"on": "session/resume", "actions": [{"error": failed_to_read("missing-id")}]},
            {"on": "session/prompt", "actions": [{"result": {"stopReason": "end_turn"}}]},
            {"on": "session/new", "actions": [{"result": {"sessionId": "fresh-session", "configOptions": []}}]}
        ]),
        Start::Resume { conversation: AgentSessionId::from("missing-id") },
        history,
    );
    let agent = h.started().await;
    let resume = h.request("session/resume").await;
    assert_eq!(resume["params"]["sessionId"], "missing-id");
    let fresh = h.request("session/new").await;
    assert_eq!(fresh["params"]["_meta"]["antigravity"]["systemPrompt"]["append"], "Roundhouse instructions");
    loop {
        if let AgentOutput::Event { body: EventBody::AgentInit { agent_session_id, recovered, .. }, .. } =
            h.next().await
        {
            assert!(recovered);
            assert_eq!(agent_session_id, Some(AgentSessionId::from("fresh-session")));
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
        Start::Resume { conversation: AgentSessionId::from("kept-id") },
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
        Start::Resume { conversation: AgentSessionId::from("gone-id") },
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
    waiting::task::until(std::time::Duration::from_secs(10), failure, || {
        interrupting.is_finished() || agent.shared.turn_done.receiver_count() != watching
    })
    .await;
    assert!(!interrupting.is_finished(), "the interrupt waits for the end");
    agent.shared.count_end(&mut agent.shared.state.lock(), Ending::Not);
    let interrupted = tokio::time::timeout(std::time::Duration::from_secs(10), interrupting).await;
    interrupted.expect("the interrupt never finished once the turn's end was counted").unwrap().unwrap();

    while let Ok(output) = h.rx.try_recv() {
        if let AgentOutput::Event { body: EventBody::TurnEnded { outcome, .. }, .. } = output {
            panic!("the interrupt ended the turn again, as {outcome:?}");
        }
    }
    let asked = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    assert!(!asked.contains("session/cancel"), "{asked}");
    agent.stop().await;
}
