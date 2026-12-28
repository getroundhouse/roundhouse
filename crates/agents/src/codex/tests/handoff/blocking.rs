#![cfg(test)]
use serde_json::json;

use super::partly_taken::{give, open as connected};
use super::script::{accepted, asked, ended, final_answer, heard, open, prompt, refusal, started, steered, until};
use crate::AgentProcess;
use crate::codex::handoff;
use crate::codex::tests::harness::Harness;

#[tokio::test(start_paused = true)]
async fn a_blocked_prompt_can_steer_the_same_turn_after_a_question_or_final_answer() {
    let question = json!({"id":"native-1","method":"item/tool/requestUserInput",
        "params":{"threadId":"thread","turnId":"one","questions":[{"id":"q","question":"Which?","options":[]}]}});
    let resolved = json!({"method":"serverRequest/resolved","params":{"threadId":"thread","requestId":"native-1"}});
    for (begin, end, blocked) in [
        (question, resolved, "asking in one, not ready"),
        (final_answer("one", false), final_answer("one", true), "running one, not ready"),
    ] {
        let (mut codex, mut said) = connected(true).await;
        codex.say(started("one")).await;
        codex.say(begin).await;
        heard(&mut said, blocked).await;

        handoff::give(&codex.shared, &prompt("b")).await.unwrap();
        assert_eq!(heard(&mut said, "b blocked").await, ["b blocked"]);
        codex.say(end).await;
        assert_eq!(heard(&mut said, "running one, ready").await, ["running one, ready"]);

        let giving = give(&codex, prompt("b")).await;
        assert_eq!(codex.take().await, "turn/steer");
        giving.await.unwrap().unwrap();
        assert_eq!(heard(&mut said, "b accepted in one").await, ["b accepted in one"]);
    }
}

#[tokio::test]
async fn a_turn_that_refuses_a_steer_is_shown_taking_none_before_the_prompt_is_blocked() {
    let not_steerable = json!({"error":{"code":-32600,"message":"cannot steer a review turn",
        "data":{"message":"cannot steer a review turn",
            "codexErrorInfo":{"activeTurnNotSteerable":{"turnKind":"review"}}}}});
    for refused in [
        not_steerable,
        refusal(-32600, "no active turn to steer"),
        refusal(-32600, "expected active turn id `one` but found `two`"),
    ] {
        let rules = json!([
            {"on":"turn/start","at":1,"actions":[accepted("one"), started("one")]},
            {"on":"turn/steer","actions":[refused, "hold-while working", ended("one")]},
            {"on":"turn/start","at":2,"actions":[accepted("two"), started("two")]},
        ]);
        let mut h = Harness::new(&rules);
        let working = h.room.path().join("working");
        std::fs::write(&working, "").unwrap();
        let agent = h.started().await;
        agent.hand_off(&prompt("a")).await.unwrap();
        until(&mut h, "a accepted in one").await;

        agent.hand_off(&prompt("b")).await.unwrap();
        assert_eq!(until(&mut h, "b blocked").await, ["running one, not ready", "b blocked"], "{refused}");
        agent.hand_off(&prompt("b")).await.unwrap();
        assert_eq!(until(&mut h, "b blocked").await, ["b blocked"], "{refused}");
        assert_eq!(asked(&h), ["turn/start", "turn/steer"], "the turn wasn't asked twice");

        std::fs::remove_file(working).unwrap();
        assert_eq!(until(&mut h, "idle, ready").await, ["turn ended: Success", "idle, ready"], "{refused}");
        agent.hand_off(&prompt("b")).await.unwrap();
        assert_eq!(until(&mut h, "b accepted in two").await, ["running two, ready", "b accepted in two"]);
        agent.stop().await;
    }
}

#[tokio::test]
async fn a_steer_refused_because_the_turn_had_just_ended_is_blocked_with_the_agent_free() {
    let rules = json!([
        {"on":"turn/start","actions":[accepted("one"), started("one")]},
        {"on":"turn/steer","actions":[ended("one"), refusal(-32600, "no active turn to steer")]},
    ]);
    let (mut h, agent) = open(&rules).await;
    agent.hand_off(&prompt("a")).await.unwrap();
    until(&mut h, "a accepted in one").await;

    agent.hand_off(&prompt("b")).await.unwrap();

    assert_eq!(until(&mut h, "b blocked").await, ["turn ended: Success", "idle, ready", "b blocked"]);
    agent.stop().await;
}

#[tokio::test]
async fn a_prompt_codex_will_never_take_is_rejected_and_its_turn_goes_on_taking_others() {
    let too_large = refusal(-32602, "Input exceeds the maximum length");
    let rules = json!([
        {"on":"turn/start","actions":[accepted("one"), started("one")]},
        {"on":"turn/steer","at":1,"actions":[too_large]},
        {"on":"turn/steer","at":2,"actions":[steered("one")]},
    ]);
    let (mut h, agent) = open(&rules).await;
    agent.hand_off(&prompt("a")).await.unwrap();
    until(&mut h, "a accepted in one").await;

    agent.hand_off(&prompt("b")).await.unwrap();
    agent.hand_off(&prompt("c")).await.unwrap();

    let said = until(&mut h, "c accepted in one").await;
    assert_eq!(said, ["b rejected: Input exceeds the maximum length", "c accepted in one"]);
    agent.stop().await;
}
