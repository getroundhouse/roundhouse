#![cfg(test)]
use protocol::capability::Control;
use protocol::worker::executions::Intent;
use serde_json::json;

use super::script::{accepted, asked, echo, ended, open, prompt, requests, started, steered, until};
use crate::AgentProcess;
use crate::codex::tests::script::turn;

#[tokio::test]
async fn a_turn_is_shown_running_before_the_prompt_that_opened_it_is_accepted_whichever_line_comes_first() {
    for (order, actions) in [
        ("the reply first", vec![accepted("one"), started("one"), echo("one", "a")]),
        ("the start first", vec![started("one"), accepted("one"), echo("one", "a")]),
        ("the reply last", vec![started("one"), echo("one", "a"), accepted("one")]),
    ] {
        let (mut h, agent) = open(&json!([{"on":"turn/start","actions":actions}])).await;

        agent.hand_off(&prompt("a")).await.unwrap();

        assert_eq!(until(&mut h, "a accepted").await, ["begin working, ready", "a accepted"], "{order}");
        agent.stop().await;
        assert_eq!(until(&mut h, "exited").await, ["exited"], "accepted once with {order}");
    }
}

#[tokio::test]
async fn an_immediate_prompt_steers_the_turn_it_was_checked_against() {
    let rules = json!([
        {"on":"turn/start","actions":[accepted("one"), started("one")]},
        {"on":"turn/steer","actions":[steered("one"), echo("one", "b")]},
    ]);
    let (mut h, agent) = open(&rules).await;
    agent.hand_off(&prompt("a")).await.unwrap();

    let mut separate = prompt("queued");
    separate.intent = Intent::SeparateTurn;
    agent.hand_off(&separate).await.unwrap();
    assert_eq!(asked(&h), ["turn/start"]);
    let said = until(&mut h, "queued blocked").await;
    assert_eq!(said, ["begin working, ready", "a accepted", "queued blocked"]);

    agent.hand_off(&prompt("b")).await.unwrap();
    assert_eq!(until(&mut h, "b accepted").await, ["b accepted"]);
    let steer = requests(&h).into_iter().find(|request| request["method"] == "turn/steer").unwrap();
    assert_eq!(steer["params"]["expectedTurnId"], "one");
    assert_eq!(steer["params"]["clientUserMessageId"], "b");
    agent.stop().await;
}

#[tokio::test]
async fn a_cancelled_turns_end_is_reported_before_the_agent_is_shown_free() {
    let interrupted = turn("thread", "one", "interrupted");
    let rules = json!([
        {"on":"turn/start","actions":[accepted("one"), started("one")]},
        {"on":"turn/interrupt","actions":[{"result":{}}, interrupted]},
    ]);
    let (mut h, agent) = open(&rules).await;
    agent.hand_off(&prompt("a")).await.unwrap();
    until(&mut h, "a accepted").await;

    agent.control(&Control::Cancel).await.unwrap();

    let said = until(&mut h, "idle, ready").await;
    assert_eq!(said, ["during working, not ready", "turn ended: Cancelled", "idle, ready"]);
    agent.stop().await;
}

#[tokio::test]
async fn a_result_without_a_start_never_offers_a_steer_and_a_late_reply_doesnt_reopen_it() {
    let actions = [ended("one"), ended("one"), accepted("one")];
    let (mut h, agent) = open(&json!([{"on":"turn/start","actions":actions}])).await;

    agent.hand_off(&prompt("a")).await.unwrap();

    assert_eq!(until(&mut h, "a accepted").await, ["turn ended: Success", "idle, ready", "a accepted"]);
    agent.stop().await;
}
