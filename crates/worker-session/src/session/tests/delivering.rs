#![cfg(test)]
use agents::AgentOutput;
use protocol::capability::settings::Effort;
use protocol::event::{EventBody, TokenUsage, TurnOutcome};
use protocol::model::{ModelName, RunId};
use protocol::prompt::ModelSelection;
use protocol::worker::sessions::{Foreground, TurnEnd, WorkerEvent};
use serde_json::json;

use super::harness::{Chat, accepted, ended, says, selection, started};
use crate::session::Fact;

#[tokio::test]
async fn a_run_shows_a_new_effort_only_when_the_agent_accepts_it() {
    let refused = json!({"error":{"code":-32600,"message":"no such effort"}});
    let mut chat = Chat::new(&json!([
        {"on":"turn/start","at":1,"actions":[accepted("one"), started("one"), ended("one", "completed")]},
        {"on":"turn/start","at":2,"actions":[{"method":"test/said","params":{}}, refused]},
        {"on":"turn/start","at":3,"actions":[accepted("two"), started("two")]},
    ]))
    .await;
    chat.deliver("a", 1);
    chat.until("idle, ready, run 1").await;

    let high = ModelSelection { effort: Effort::High, ..selection() };
    let ask = |chat: &Chat, id, run| {
        let mut delivery = chat.delivery(id, run);
        delivery.handoff.prompt = delivery.handoff.prompt.with_selection(high.clone());
        chat.hub.deliver(delivery).unwrap();
    };
    ask(&chat, "b", 2);
    assert_eq!(chat.until("b rejected: no such effort").await, ["b rejected: no such effort"]);

    ask(&chat, "c", 3);
    let running = loop {
        if let Fact::Event(WorkerEvent::ExecutionChanged(now)) = chat.next().await
            && matches!(now.foreground, Foreground::Running { .. })
        {
            break now.run.unwrap();
        }
    };
    assert_eq!((running.id, running.selection), (RunId::new(1), high));
    assert_eq!(chat.until("c accepted in two").await, ["c accepted in two"]);
}

#[tokio::test]
async fn a_prompt_for_its_own_turn_waits_for_the_foreground_and_can_follow_a_failed_turn() {
    let mut chat = Chat::new(&json!([
        {"on":"turn/start","at":1,"actions":[
            accepted("one"), started("one"), "hold-while working", ended("one", "failed")
        ]},
        {"on":"turn/start","at":2,"actions":[accepted("two"), started("two")]},
    ]))
    .await;
    chat.hold("working");
    chat.deliver("a", 1);
    chat.until("a accepted in one").await;

    chat.deliver_separately("b", 2);
    assert_eq!(chat.until("b blocked").await, ["b blocked"], "the running turn, still taking input, is the reason");
    chat.deliver_separately("b", 3);
    assert_eq!(chat.until("b blocked").await, ["b blocked"]);
    chat.release("working");
    assert_eq!(chat.until("idle, ready, run 1").await, ["one ended: Error", "idle, ready, run 1"]);
    assert_eq!(chat.asked(), ["thread/start", "turn/start"]);
    chat.deliver_separately("b", 4);

    assert_eq!(chat.until("b accepted in two").await, ["running two, ready, run 1", "b accepted in two"]);
    assert_eq!(chat.asked(), ["thread/start", "turn/start", "turn/start"], "it never steered");
}

#[tokio::test]
async fn a_turns_end_is_published_once_with_what_the_agent_said_of_it() {
    let counts = json!({"inputTokens":120,"cachedInputTokens":80,"cacheWriteInputTokens":10,"outputTokens":9,
        "reasoningOutputTokens":4,"totalTokens":129});
    let usage = json!({"method":"thread/tokenUsage/updated","params":{"threadId":"thread","turnId":"one",
        "tokenUsage":{"last":counts,"total":counts,"modelContextWindow":258_400}}});
    let mut chat = Chat::new(&json!([{"on":"turn/start","actions":[
        accepted("one"), started("one"), says("one", "Done"), usage, ended("one", "completed")
    ]}]))
    .await;

    chat.deliver("a", 1);

    let mut ends = Vec::new();
    loop {
        match chat.next().await {
            Fact::Event(WorkerEvent::TurnEnded { turn, end, .. }) => ends.push((turn, *end)),
            Fact::Said { output, .. }
                if matches!(output.as_ref(), AgentOutput::Event { body: EventBody::TurnEnded { .. }, .. }) =>
            {
                panic!("said a second time")
            }
            Fact::Event(WorkerEvent::ExecutionChanged(now))
                if !ends.is_empty() && now.foreground == Foreground::Idle =>
            {
                break;
            }
            Fact::Event(_) | Fact::PromptUnsettled { .. } | Fact::Live { .. } | Fact::Said { .. } => {}
        }
    }
    let tokens = TokenUsage { input_tokens: 30, output_tokens: 9, cache_read_tokens: 80, cache_write_tokens: 10 };
    let end = TurnEnd {
        outcome: TurnOutcome::Success,
        errors: vec![],
        result: Some("Done".into()),
        duration_ms: None,
        cost_usd: None,
        num_turns: None,
        models: vec![ModelName::named("gpt-6-luna")],
        tokens: Some(tokens),
        only_compacted: false,
        request_failed: false,
    };
    assert_eq!(ends, [(Some("one".into()), end)]);
}
