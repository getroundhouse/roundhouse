#![cfg(test)]
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::model::Seq;
use protocol::prompt::Prompt;
use serde_json::json;

use super::harness::Harness;
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

fn turn(id: &str, complete: bool) -> Vec<serde_json::Value> {
    let mut events =
        vec![json!({"result":{"turn":{"id":id}}}), json!({"method":"turn/started","params":{"turn":{"id":id}}})];
    if complete {
        events.push(json!({"method":"turn/completed","params":{"turn":{"id":id,"status":"completed"}}}));
    }
    events
}

#[tokio::test]
async fn title_checks_send_the_same_standard_tier_as_chats() {
    use protocol::capability::settings::{Effort, Speed};
    use protocol::model::{AgentKind, ModelName};
    let room = tempfile::tempdir().unwrap();
    let script =
        json!([{"on":"config/read","actions":[{"result":{}}]}, {"on":"turn/start","actions":turn("title",true)}]);
    std::fs::write(room.path().join("native-script.json"), script.to_string()).unwrap();
    let mut options = crate::AgentOptions::default();
    options.binary.explicit = Some(super::harness::program());
    let selection = protocol::prompt::ModelSelection {
        agent: AgentKind::Codex,
        model: ModelName::named("gpt-6-luna"),
        effort: Effort::Low,
        speed: Speed::Standard,
    };
    crate::check_title(selection, "Check the title".into(), Prompt::new("sample"), &options, room.path())
        .await
        .unwrap();
    let recorded = std::fs::read_to_string(room.path().join("native-requests.jsonl")).unwrap();
    let start = recorded.lines().find(|s| s.contains("turn/start")).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(start).unwrap()["params"]["serviceTier"], "default");
}

#[tokio::test]
async fn a_late_start_reply_cannot_reopen_a_turn_after_another_has_finished() {
    let mut actions = turn("first", true);
    let reply = actions.remove(0);
    actions.extend(turn("next", true).into_iter().skip(1));
    actions.push(reply);
    let mut h = Harness::new(&json!([{"on":"turn/start","actions":actions}]));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();

    let active = agent.shared.state.lock().turn.clone();
    agent.stop().await;
    assert_eq!(active, None, "a prompt now would steer the finished turn");
}

#[tokio::test]
async fn stop_during_startup_interrupts_the_turn_once_codex_announces_it() {
    let mut first = turn("first", false);
    let reply = first.remove(0);
    let mut h = Harness::new(&json!([
        {"on":"turn/start","at":1,"actions":[reply]},
        {"on":"test/begin","actions":first},
        {"on":"turn/interrupt","actions":[{"result":{}},super::script::turn("thread","first","interrupted")]},
        {"on":"turn/start","at":2,"actions":turn("second",true)}
    ]));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();

    // Poll Stop before letting the stand-in send turn/started, with both writes on the same pipe.
    let (cancelled, begun) = tokio::join!(
        biased;
        agent.cancel(),
        agent.shared.rpc.notify("test/begin", json!({})),
    );
    begun.unwrap();
    cancelled.unwrap();
    agent.prompt(Seq::new(2), &Prompt::new("second")).await.unwrap();

    let mut started = false;
    let mut interrupts = Vec::new();
    let mut ends = Vec::new();
    while ends.len() < 2 {
        let AgentOutput::Event { body, raw, .. } = h.next().await else { continue };
        if let EventBody::AgentState { state: AgentRunState::Running } = body {
            started = true;
        }
        if let EventBody::TurnEnded { outcome, .. } = body {
            ends.push(outcome);
        }
        if matches!(body, EventBody::AgentOther { kind, .. } if kind == "test/request") {
            let request: serde_json::Value = serde_json::from_str(&raw.unwrap()).unwrap();
            if request["params"]["method"] == "turn/interrupt" {
                assert!(started, "Codex can refuse an interrupt before turn/started");
                interrupts.push(request["params"]["params"].clone());
            }
        }
    }
    assert_eq!(interrupts, [json!({"threadId":"thread","turnId":"first"})]);
    assert_eq!(ends, [TurnOutcome::Cancelled, TurnOutcome::Success]);
    agent.stop().await;
}

#[tokio::test]
async fn cancelling_as_the_turn_finishes_records_how_it_finished_and_keeps_codex_running() {
    // The turn ends before Codex reads the interrupt, which it then refuses. Its end can reach the adapter before the
    // refusal or after it.
    let finished = json!({"method":"turn/completed","params":{"turn":{"id":"first","status":"completed"}}});
    let refusal = json!({"error":{"code":-32600,"message":"no active turn to interrupt"}});
    let refused = json!({"method":"test/refused","params":{}});
    for end_first in [true, false] {
        let on_interrupt =
            if end_first { vec![finished.clone(), refusal.clone()] } else { vec![refusal.clone(), refused.clone()] };
        let mut h = Harness::new(&json!([
            {"on":"turn/start","actions":turn("first",false)},
            {"on":"turn/interrupt","actions":on_interrupt},
            {"on":"test/finish","actions":[finished]}
        ]));
        let agent = h.started().await;
        agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();
        let interrupting = tokio::spawn({
            let agent = agent.clone();
            async move { agent.cancel().await }
        });
        if !end_first {
            loop {
                let output = h.next().await;
                if matches!(output, AgentOutput::Event { body: EventBody::AgentOther { kind, .. }, .. } if kind == "test/refused")
                {
                    break;
                }
            }
            agent.shared.rpc.write(&json!({"method":"test/finish"})).await.unwrap();
        }
        interrupting.await.unwrap().unwrap();
        assert!(!agent.is_gone(), "a refusal from a turn that had ended stops nothing");
        agent.stop().await;
        let mut ends = Vec::new();
        while let Some(output) = h.rx.recv().await {
            if let AgentOutput::Event { body: EventBody::TurnEnded { outcome, .. }, .. } = output {
                ends.push(outcome);
            }
        }
        assert_eq!(ends, [TurnOutcome::Success], "the turn is recorded once, as it ended");
    }
}

/// The turn's end follows the refusal, which an interrupt that waited for it would take as done.
#[tokio::test]
async fn an_interrupt_refused_while_the_turn_goes_on_stops_codex_at_once() {
    let refusal = json!({"error":{"code":-32600,"message":"expected active turn id `other` but found `first`"}});
    let completion = json!({"method":"turn/completed","params":{"turn":{"id":"first","status":"completed"}}});
    let mut h = Harness::new(&json!([
        {"on":"turn/start","actions":turn("first",false)},
        {"on":"turn/interrupt","actions":[refusal, completion]}
    ]));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();

    let interrupted = agent.cancel().await;

    assert!(interrupted.is_err(), "the interrupt waited for the turn's end, and took it as done");
    assert!(agent.is_gone(), "a turn that may still be going is stopped with its process");
}

#[tokio::test]
async fn a_handoff_injects_history_into_the_new_thread_before_announcing_it_or_starting_a_turn() {
    use protocol::capability::conversation::{HistoryItem, Start};

    let script = json!([
        {"on":"thread/start","actions":[{"result":{"thread":{"id":"fresh"},"model":"gpt-6-luna"}}]},
        {"on":"thread/inject_items","actions":[{"result":{}}]},
        {"on":"turn/start","actions":turn("first",true)}
    ]);
    let start = Start::Handoff { conversation: None, history: vec![HistoryItem::User { text: "plan".into() }] };
    let mut h = Harness::starting(&script, crate::AgentOptions::default(), start);
    let agent = h.started().await;
    let mut injected = false;
    loop {
        if let AgentOutput::Event { body, raw, .. } = h.next().await {
            if let EventBody::AgentInit { agent_conversation_id, .. } = body {
                assert_eq!(agent_conversation_id.unwrap().as_str(), "fresh");
                assert!(injected, "the worker announced an unseeded thread");
                break;
            }
            if let EventBody::AgentOther { kind, .. } = body
                && kind == "test/request"
            {
                let request: serde_json::Value = serde_json::from_str(&raw.unwrap()).unwrap();
                let method = &request["params"]["method"];
                assert_ne!(method, "turn/start");
                if method == "thread/inject_items" {
                    assert!(!injected);
                    let params = &request["params"]["params"];
                    assert_eq!(params["threadId"], "fresh");
                    assert_eq!(params["items"][0]["content"][0]["text"], "plan");
                    injected = true;
                }
            }
        }
    }
    agent.prompt(Seq::FIRST, &Prompt::new("implement")).await.unwrap();
    assert_eq!(h.request("turn/start").await["params"]["threadId"], "fresh");
    agent.stop().await;
}
