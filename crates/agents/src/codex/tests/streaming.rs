use std::sync::Arc;

use protocol::event::{ContentBlock, EventBody};
use protocol::model::{RunId, Seq};
use protocol::prompt::Prompt;
use protocol::tail::Tail;
use serde_json::{Value, json};

use super::harness::Harness;
use super::script::{item, turn};
use crate::codex::running::CodexProcess;
use crate::testing::Asking;
use crate::{AgentError, AgentOutput, AgentProcess};

fn text(id: &str, words: &str) -> Value {
    json!({"method":"item/agentMessage/delta","params":{"threadId":"thread","turnId":"first",
        "itemId":id,"delta":words}})
}

async fn writing(phase: Option<&str>) -> (Harness, Arc<CodexProcess>, Tail) {
    let start = json!({"type":"agentMessage","id":"old","text":"","phase":phase});
    let finished = json!({"type":"agentMessage","id":"old","text":"Half a sentence and the rest.","phase":phase});
    let answer = json!({"type":"agentMessage","id":"new","text":"New answer"});
    let taken = |id| item("thread", id, json!({"type":"userMessage"}), true);
    let mut h = Harness::new(&json!([
        {"on":"turn/start","at":1,"actions":[
            {"result":{"turn":{"id":"first"}}},turn("thread","first","inProgress"),taken("first"),
            item("thread","first",start,false),text("old","Half a sentence")
        ]},
        {"on":"turn/steer","actions":[
            {"result":{"turnId":"first"}},taken("first"),
            text("new", "New answer"),item("thread","first",answer,true)
        ]},
        {"on":"test/retry","actions":[
            {"method":"error","params":{"threadId":"thread","turnId":"first","willRetry":true,
                "error":{"message":"Reconnecting... 1/3"}}}
        ]},
        {"on":"test/finish","actions":[
            text("old"," and the rest."),item("thread","first",finished,true),turn("thread","first","completed")
        ]},
        {"on":"turn/start","at":2,"actions":[
            {"result":{"turn":{"id":"second"}}},turn("thread","second","inProgress"),taken("second")
        ]}
    ]));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();
    let mut tail = Tail::default();
    loop {
        if let AgentOutput::Delta(delta) = h.next().await {
            tail.apply(&delta);
            if tail.messages[0].blocks[0].text == "Half a sentence" {
                return (h, agent, tail);
            }
        }
    }
}

#[tokio::test]
async fn a_prompt_during_the_final_answer_waits_for_the_whole_reply_then_starts_the_next_turn() {
    let (mut h, agent, mut tail) = writing(Some("final_answer")).await;
    let next = Prompt::new("A followed chat ended its turn");

    let sent = agent.prompt(Seq::new(2), &next).await;

    assert!(matches!(sent, Err(AgentError::AfterTheTurn)), "{sent:?}");
    agent.shared.rpc.write(&json!({"method":"test/finish"})).await.unwrap();
    let full = "Half a sentence and the rest.";
    let mut recorded = false;
    loop {
        match &h.next().await {
            AgentOutput::Delta(delta) => tail.apply(delta),
            AgentOutput::Event { body: body @ EventBody::Assistant { blocks, .. }, .. } => {
                assert_eq!(tail.messages[0].blocks[0].text, full);
                tail.on_agent_event(RunId::new(1), body);
                assert!(tail.is_empty());
                assert!(matches!(&blocks[..], [ContentBlock::Text { text, .. }] if text == full));
                recorded = true;
            }
            AgentOutput::Event { body: EventBody::TurnEnded { result, .. }, .. } => {
                assert!(recorded);
                assert_eq!(result.as_deref(), Some(full));
                break;
            }
            AgentOutput::Event { body: EventBody::PromptTaken { .. } | EventBody::PromptDropped { .. }, .. } => {
                panic!("the first turn settled the deferred prompt")
            }
            AgentOutput::Event { .. }
            | AgentOutput::Retrying(_)
            | AgentOutput::Report(_)
            | AgentOutput::Exited { .. } => {}
        }
    }

    agent.prompt(Seq::new(2), &next).await.unwrap();
    assert_eq!(h.request("turn/start").await["params"]["input"][0]["text"], next.text);
    loop {
        if let AgentOutput::Event { body: EventBody::PromptTaken { prompt }, .. } = h.next().await {
            assert_eq!(prompt, Seq::new(2));
            break;
        }
    }
    agent.stop().await;
}

#[tokio::test]
async fn retrying_an_abandoned_answer_lets_the_agent_take_a_steer_again() {
    let (mut h, agent, _) = writing(Some("final_answer")).await;
    agent.shared.rpc.write(&json!({"method":"test/retry"})).await.unwrap();
    while !matches!(h.next().await, AgentOutput::Retrying(_)) {}

    agent.prompt(Seq::new(2), &Prompt::new("second")).await.unwrap();

    assert_eq!(h.request("turn/steer").await["params"]["expectedTurnId"], "first");
    agent.stop().await;
}

#[tokio::test]
async fn steering_during_commentary_or_unmarked_text_removes_the_unfinished_text_before_the_next_reply() {
    for phase in [Some("commentary"), None] {
        let (mut h, agent, mut tail) = writing(phase).await;

        agent.prompt(Seq::new(2), &Prompt::new("second")).await.unwrap();

        let mut taken = false;
        loop {
            match h.next().await {
                AgentOutput::Delta(delta) => tail.apply(&delta),
                AgentOutput::Event { body: EventBody::PromptTaken { prompt }, .. } => {
                    assert_eq!(prompt, Seq::new(2));
                    assert!(tail.is_empty(), "{tail:?}");
                    taken = true;
                }
                AgentOutput::Event { body: body @ EventBody::Assistant { .. }, .. } => {
                    assert!(taken);
                    assert_eq!(tail.messages[0].blocks[0].text, "New answer");
                    tail.on_agent_event(RunId::new(1), &body);
                    assert!(tail.is_empty(), "{tail:?}");
                    break;
                }
                AgentOutput::Event { .. }
                | AgentOutput::Retrying(_)
                | AgentOutput::Report(_)
                | AgentOutput::Exited { .. } => {}
            }
        }
        agent.stop().await;
    }
}
