#![cfg(test)]
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{RunId, Seq};
use protocol::prompt::Prompt;
use protocol::tail::Tail;
use serde_json::json;

use super::harness::Harness;
use super::script::item;
use crate::testing::Asking;
use crate::{AgentError, AgentOutput, AgentProcess};

fn turn(id: &str, complete: bool) -> Vec<serde_json::Value> {
    let mut events = vec![
        json!({"result":{"turn":{"id":id}}}),
        json!({"method":"turn/started","params":{"turn":{"id":id}}}),
        json!({"method":"item/completed","params":{"item":{"type":"userMessage"}}}),
    ];
    if complete {
        events.push(json!({"method":"turn/completed","params":{"turn":{"id":id,"status":"completed"}}}));
    }
    events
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
async fn steering_while_codex_writes_removes_the_unfinished_text_before_the_next_reply() {
    let mut start = turn("first", false);
    let text = |id: &str, words: &str| {
        json!({"method":"item/agentMessage/delta","params":{"threadId":"thread","turnId":"first",
            "itemId":id,"delta":words}})
    };
    start.push(item("thread", "first", json!({"type":"agentMessage","id":"old","text":""}), false));
    start.push(text("old", "Half a sentence"));
    let answer = json!({"type":"agentMessage","id":"new","text":"New answer"});
    let mut h = Harness::new(&json!([
        {"on":"turn/start","actions":start},
        {"on":"turn/steer","actions":[
            {"result":{"turnId":"first"}},
            item("thread", "first", json!({"type":"userMessage"}), true),
            text("new", "New answer"),
            item("thread", "first", answer, true)
        ]}
    ]));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();
    let mut tail = Tail::default();
    loop {
        if let AgentOutput::Delta(delta) = h.next().await {
            tail.apply(&delta);
            if tail.messages[0].blocks[0].text == "Half a sentence" {
                break;
            }
        }
    }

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

#[tokio::test]
async fn steering_crosses_completion_in_either_order_without_losing_or_duplicating_the_prompt() {
    // What Codex answers a steer of a turn that has ended.
    let refusal = json!({"error":{"code":-32600,"message":"no active turn to steer"}});
    let completion = json!({"method":"turn/completed","params":{"turn":{"id":"first","status":"completed"}}});
    for order in [vec![refusal.clone(), completion.clone()], vec![completion, refusal]] {
        let mut h = Harness::new(&json!([
            {"on":"turn/start","at":1,"actions":turn("first",false)},
            {"on":"turn/start","at":2,"actions":turn("second",true)},
            {"on":"turn/steer","actions":order}
        ]));
        let agent = h.started().await;
        agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();
        loop {
            if matches!(h.next().await, AgentOutput::Event { body: EventBody::PromptTaken { .. }, .. }) {
                break;
            }
        }
        agent.prompt(Seq::new(2), &Prompt::new("second")).await.unwrap();
        let mut done = agent.shared.turn_done.subscribe();
        tokio::time::timeout(
            std::time::Duration::from_secs(10),
            done.wait_for(|id| id.as_ref().is_some_and(|id| id.0 == "second")),
        )
        .await
        .unwrap()
        .unwrap();
        agent.stop().await;
        let mut taken = Vec::new();
        let mut starts = 0;
        while let Some(output) = h.rx.recv().await {
            if let AgentOutput::Event { body, raw, .. } = output {
                if let EventBody::PromptTaken { prompt } = body {
                    taken.push(prompt);
                }
                assert!(!matches!(body, EventBody::PromptDropped { .. }), "{body:?}");
                if let EventBody::AgentOther { kind, .. } = body
                    && kind == "test/request"
                {
                    let value: serde_json::Value = serde_json::from_str(&raw.unwrap()).unwrap();
                    if value["params"]["method"] == "turn/start" {
                        starts += 1;
                    }
                }
            }
        }
        assert_eq!(taken, [Seq::new(2)]);
        assert_eq!(starts, 1);
    }
}

#[tokio::test]
async fn a_missing_intake_reply_is_settled_after_shutdown_without_a_restartable_refusal() {
    for echo in [false, true] {
        let mut messages = if echo { turn("first", false).into_iter().skip(1).collect::<Vec<_>>() } else { Vec::new() };
        messages.push(json!({"method":"test/ready","params":{}}));
        let mut h = Harness::new(&json!([{"on":"turn/start","actions":messages}]));
        let agent = h.started().await;
        let sender = agent.clone();
        let sending = tokio::spawn(async move { sender.prompt(Seq::FIRST, &Prompt::new("first")).await });
        let mut taken = 0;
        loop {
            match h.next().await {
                AgentOutput::Event { body: EventBody::PromptTaken { .. }, .. } => taken += 1,
                AgentOutput::Event { body: EventBody::AgentOther { kind, .. }, .. } if kind == "test/ready" => break,
                AgentOutput::Event { .. }
                | AgentOutput::Delta(_)
                | AgentOutput::Retrying(_)
                | AgentOutput::Report(_)
                | AgentOutput::Exited { .. } => {}
            }
        }
        tokio::time::pause();
        tokio::time::advance(std::time::Duration::from_secs(31)).await;
        tokio::time::resume();
        assert!(sending.await.unwrap().is_ok());
        assert!(agent.is_gone());
        let mut dropped = 0;
        while let Some(output) = h.rx.recv().await {
            match output {
                AgentOutput::Event { body: EventBody::PromptTaken { .. }, .. } => taken += 1,
                AgentOutput::Event { body: EventBody::PromptDropped { .. }, .. } => dropped += 1,
                AgentOutput::Event { .. }
                | AgentOutput::Delta(_)
                | AgentOutput::Retrying(_)
                | AgentOutput::Report(_)
                | AgentOutput::Exited { .. } => {}
            }
        }
        assert_eq!((taken, dropped), if echo { (1, 0) } else { (0, 1) });
    }
}

#[tokio::test]
async fn a_broken_input_pipe_stops_the_process_and_settles_the_prompt() {
    let mut h = Harness::new(&json!([{"on":"thread/start","actions":[
        {"result":{"thread":{"id":"thread"}}},"close-input"
    ]}]));
    let agent = h.started().await;
    loop {
        if let AgentOutput::Event { body: EventBody::AgentOther { kind, .. }, .. } = h.next().await
            && kind == "test/ready"
        {
            break;
        }
    }
    assert!(agent.prompt(Seq::FIRST, &Prompt::new("undelivered")).await.is_ok());
    assert!(agent.is_gone());
    let mut dropped = 0;
    while let Some(output) = h.rx.recv().await {
        match output {
            AgentOutput::Event { body: EventBody::PromptTaken { .. }, .. } => panic!("broken pipe took a prompt"),
            AgentOutput::Event { body: EventBody::PromptDropped { .. }, .. } => dropped += 1,
            AgentOutput::Event { .. }
            | AgentOutput::Delta(_)
            | AgentOutput::Retrying(_)
            | AgentOutput::Report(_)
            | AgentOutput::Exited { .. } => {}
        }
    }
    assert_eq!(dropped, 1);
}

#[tokio::test]
async fn a_prompt_codex_failed_on_or_answered_with_nothing_stops_it_and_is_dropped_once() {
    // An error inside Codex as it carried the request out, or a reply with no result, doesn't prove it took nothing.
    for answer in [json!({"error":{"code":-32603,"message":"internal error"}}), json!({})] {
        let mut h = Harness::new(&json!([{"on":"turn/start","actions":[answer]}]));
        let agent = h.started().await;
        assert!(agent.prompt(Seq::FIRST, &Prompt::new("first")).await.is_ok(), "the prompt isn't refused");
        assert!(agent.is_gone(), "Codex is stopped rather than left in a state nobody knows");
        let mut dropped = 0;
        while let Some(output) = h.rx.recv().await {
            if let AgentOutput::Event { body: EventBody::PromptDropped { .. }, .. } = output {
                dropped += 1;
            }
        }
        assert_eq!(dropped, 1);
    }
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
        loop {
            if matches!(h.next().await, AgentOutput::Event { body: EventBody::PromptTaken { .. }, .. }) {
                break;
            }
        }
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
    loop {
        if matches!(h.next().await, AgentOutput::Event { body: EventBody::PromptTaken { .. }, .. }) {
            break;
        }
    }

    let interrupted = agent.cancel().await;

    assert!(interrupted.is_err(), "the interrupt waited for the turn's end, and took it as done");
    assert!(agent.is_gone(), "a turn that may still be going is stopped with its process");
}

/// The turn's end follows the refusal, which a prompt that waited for it would go on to start.
#[tokio::test]
async fn a_steer_refused_while_the_turn_goes_on_is_for_after_the_turn_at_once() {
    let refusal = json!({"error":{"code":-32600,"message":"cannot steer a review turn"}});
    let completion = json!({"method":"turn/completed","params":{"turn":{"id":"first","status":"completed"}}});
    let mut h = Harness::new(&json!([
        {"on":"turn/start","actions":turn("first",false)},
        {"on":"turn/steer","actions":[refusal, completion]}
    ]));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("first")).await.unwrap();
    loop {
        if matches!(h.next().await, AgentOutput::Event { body: EventBody::PromptTaken { .. }, .. }) {
            break;
        }
    }

    let steered = agent.prompt(Seq::new(2), &Prompt::new("second")).await;

    assert!(matches!(steered, Err(AgentError::AfterTheTurn)), "not waited for, nor a failure: {steered:?}");
    assert!(!agent.is_gone(), "a refused prompt leaves Codex running");
    agent.stop().await;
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
            if let EventBody::AgentInit { agent_session_id, .. } = body {
                assert_eq!(agent_session_id.unwrap().as_str(), "fresh");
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
