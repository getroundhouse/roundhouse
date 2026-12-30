#![cfg(test)]
//! A prompt between two of a goal's turns. Codex can start the next one before it reads the prompt, which then joins
//! that turn without its own settings.

use std::pin::pin;
use std::sync::Arc;

use protocol::worker::executions::Intent;
use serde_json::{Value, json};

use super::script::{accepted, asked, ended, launched, others, requests, started, steered, until, with};
use crate::AgentProcess;
use crate::codex::running::CodexProcess;
use crate::codex::tests::harness::Harness;
use crate::testing::waits;

const SET_BY_B: &str = "begin working, ready, gpt-6-sol at High";

fn goal(status: &str) -> Value {
    json!({"method":"thread/goal/updated","params":{"threadId":"thread","turnId":null,"goal":{"threadId":"thread",
        "createdAt":1,"objective":"Fix the build","status":status,"tokenBudget":null,"tokensUsed":0,
        "timeUsedSeconds":0}}})
}

fn cleared() -> Value {
    json!({"method":"thread/goal/cleared","params":{"threadId":"thread"}})
}

/// Codex has ended the turn that took `a`, in which its goal came to be at `status`. It then says `after`, once
/// [`Harness::goes_on`]. The next turn it's asked for is `two`.
async fn between_turns(status: &str, after: &[Value]) -> (Harness, Arc<CodexProcess>) {
    let mut first = vec![accepted("one"), started("one"), goal(status), ended("one"), json!("hold-while resting")];
    first.extend_from_slice(after);
    let mut h = Harness::new(&json!([
        {"on":"turn/start","at":1,"actions":first},
        {"on":"turn/start","at":2,"actions":[accepted("two"), started("two")]},
        {"on":"turn/steer","actions":[steered("own")]},
    ]));
    std::fs::write(h.room.path().join("resting"), "").unwrap();
    let agent = h.started().await;
    agent.hand_off(&with(&launched(), "a")).await.unwrap();
    until(&mut h, "turn ended: Success").await;
    until(&mut h, "idle, ready").await;
    (h, agent)
}

impl Harness {
    fn goes_on(&self) {
        std::fs::remove_file(self.room.path().join("resting")).unwrap();
    }
}

#[tokio::test]
async fn a_prompt_with_other_settings_is_blocked_while_the_goal_is_active_and_later_goes_as_it_was_sent() {
    for (then, said) in [
        (goal("paused"), "goal Paused"),
        (goal("blocked"), "goal Blocked"),
        (goal("budgetLimited"), "goal OverBudget"),
        (goal("usageLimited"), "goal Limited"),
        (goal("complete"), "goal Met"),
        (cleared(), "no goal"),
    ] {
        let (mut h, agent) = between_turns("active", &[then]).await;
        for intent in [Intent::Immediate, Intent::SeparateTurn] {
            let mut prompt = with(&others(), "b");
            prompt.intent = intent;
            agent.hand_off(&prompt).await.unwrap();
            assert_eq!(until(&mut h, "b blocked").await, ["b blocked"], "its reason was reported first");
        }
        assert_eq!(asked(&h), ["turn/start"], "Codex wasn't asked");

        h.goes_on();
        until(&mut h, said).await;
        agent.hand_off(&with(&others(), "b")).await.unwrap();
        assert_eq!(until(&mut h, "b accepted").await, [SET_BY_B, "b accepted"], "{said}");
        let sent = requests(&h).into_iter().rfind(|request| request["method"] == "turn/start").unwrap();
        assert_eq!((&sent["params"]["model"], &sent["params"]["effort"]), (&json!("gpt-6-sol"), &json!("high")));
        agent.stop().await;
    }
}

#[tokio::test]
async fn a_prompt_with_the_settings_codex_already_has_goes_whatever_the_goal_is() {
    for status in ["active", "paused", "blocked"] {
        let (mut h, agent) = between_turns(status, &[]).await;
        h.goes_on();
        agent.hand_off(&with(&launched(), "b")).await.unwrap();
        assert_eq!(until(&mut h, "b accepted").await, ["begin working, ready", "b accepted"], "{status}");
        agent.stop().await;
    }

    let (mut h, agent) = between_turns("active", &[started("own")]).await;
    h.goes_on();
    until(&mut h, "begin working, ready").await;
    agent.hand_off(&with(&launched(), "b")).await.unwrap();
    assert_eq!(until(&mut h, "b accepted").await, ["b accepted"]);
    assert_eq!(asked(&h), ["turn/start", "turn/steer"]);
    agent.stop().await;
}

#[tokio::test]
async fn a_prompt_waiting_behind_a_control_uses_the_latest_goal_and_turn() {
    for (before, change, reported, outcome) in [
        ("paused", goal("active"), "goal Active", &["b blocked"][..]),
        ("active", goal("paused"), "goal Paused", &[SET_BY_B, "b accepted"]),
        ("paused", started("own"), "begin working, ready", &["b blocked"]),
    ] {
        let (mut h, agent) = between_turns(before, &[change]).await;
        let control = agent.shared.controls.lock().await;
        let prompt = with(&others(), "b");
        let mut giving = pin!(agent.hand_off(&prompt));
        assert!(waits(giving.as_mut()).await);

        h.goes_on();
        until(&mut h, reported).await;
        drop(control);
        giving.await.unwrap();

        if outcome == ["b blocked"] {
            assert_eq!(asked(&h), ["turn/start"], "{reported}");
        }
        assert_eq!(until(&mut h, outcome.last().unwrap()).await, outcome, "{reported}");
        agent.stop().await;
    }
}
