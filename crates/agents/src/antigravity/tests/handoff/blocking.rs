#![cfg(test)]
use protocol::capability::Control;
use protocol::capability::settings::{Effort, Settings, Speed};
use protocol::model::{AgentKind, ModelName, Seq};
use protocol::prompt::ModelSelection;
use protocol::worker::executions::Intent;
use serde_json::{Value, json};

use super::script::{chunk, end, launched, open, prompt, prompted, record, requests, until};
use crate::antigravity::state::Ending;
use crate::antigravity::tests::harness::Harness;
use crate::testing::{Asking as _, waits};
use crate::{AgentError, AgentProcess as _, Handoff};

fn with(id: &str, selection: ModelSelection) -> Handoff {
    let mut handoff = prompt(id);
    handoff.prompt = handoff.prompt.with_selection(selection);
    handoff
}

/// The model and effort `agy` was set to, in the order it was.
fn set(h: &Harness) -> Vec<String> {
    let set = requests(h).into_iter().filter(|request| request["method"] == "session/set_config_option");
    set.map(|request| request["params"]["value"].as_str().unwrap().to_owned()).collect()
}

fn offering(efforts: &[&str]) -> Value {
    let efforts: Vec<_> = efforts.iter().map(|effort| json!({"value": effort, "name": effort})).collect();
    json!({"result": {"configOptions": [{"id": "thought_level", "currentValue": "high", "options": efforts}]}})
}

#[tokio::test]
async fn a_prompt_that_cant_join_the_turn_is_blocked_after_the_foreground_that_shows_why() {
    let (mut h, agent) = open(&json!([])).await;
    agent.hand_off(&prompt("a")).await.unwrap();
    record(&h, 0);
    until(&mut h, "a accepted").await;

    let mut separate = prompt("queued");
    separate.intent = Intent::SeparateTurn;
    agent.hand_off(&separate).await.unwrap();
    assert_eq!(until(&mut h, "queued blocked").await, ["queued blocked"]);
    let other = ModelSelection { effort: Effort::Low, ..launched() };
    agent.hand_off(&with("other", other)).await.unwrap();
    assert_eq!(until(&mut h, "other blocked").await, ["other blocked"]);

    // Where the reader leaves a turn whose last prompt was answered, while its end is recorded.
    agent.shared.state.lock().ending = Ending::Recording;
    agent.hand_off(&prompt("late")).await.unwrap();
    assert_eq!(until(&mut h, "late blocked").await, ["during working, not ready", "late blocked"]);
    assert_eq!(prompted(&h).len(), 1);
    agent.stop().await;
}

#[tokio::test]
async fn a_prompt_is_blocked_while_the_conversation_is_compacted() {
    let (mut h, agent) = open(&json!([])).await;
    agent.compact(Seq::FIRST, None).await.unwrap();

    agent.hand_off(&prompt("a")).await.unwrap();

    assert_eq!(until(&mut h, "a blocked").await, ["idle, not ready", "a blocked"]);
    record(&h, 0);
    assert_eq!(until(&mut h, "begin working, not ready").await, ["begin working, not ready"]);
    agent.stop().await;
}

#[tokio::test]
async fn an_idle_agent_is_set_to_what_the_prompt_asks_for_before_its_sent() {
    let efforts = offering(&["low", "high"]);
    let rules = json!([
        {"on": "session/set_config_option", "actions": [efforts]},
        {"on": "session/prompt", "actions": [chunk(1, "Done."), end()]},
    ]);
    let (mut h, agent) = open(&rules).await;
    let launching = set(&h).len();
    let other = ModelSelection { model: ModelName::named("gemini-4-xenon"), effort: Effort::Low, ..launched() };

    agent.hand_off(&with("a", other)).await.unwrap();

    let said = until(&mut h, "idle, ready, gemini-4-xenon at Low").await;
    assert_eq!(
        said,
        [
            "begin working, ready, gemini-4-xenon at Low",
            "during working, not ready, gemini-4-xenon at Low",
            "a accepted",
            "turn ended: Success on gemini-4-xenon",
            "idle, ready, gemini-4-xenon at Low"
        ]
    );
    assert_eq!(set(&h)[launching..], ["gemini-4-xenon", "low"]);
    agent.stop().await;
}

#[tokio::test]
async fn what_this_agent_cant_be_set_to_is_rejected_and_leaves_its_settings_alone() {
    let rules = json!([{"on": "session/set_config_option", "actions": [offering(&["high"])]}]);
    let (mut h, agent) = open(&rules).await;

    for (selection, why) in [
        (
            ModelSelection { agent: AgentKind::Codex, ..launched() },
            "The prompt is for another agent, and Antigravity is still running",
        ),
        (ModelSelection { speed: Speed::Fast, ..launched() }, "Antigravity has no speeds to choose from"),
        (
            ModelSelection { model: ModelName::named("gemini-4-xenon"), effort: Effort::Low, ..launched() },
            "This Antigravity model does not offer that effort",
        ),
    ] {
        agent.hand_off(&with("a", selection)).await.unwrap();
        let rejected = format!("a rejected: {why}");
        let said = until(&mut h, &rejected).await;
        assert!(said.iter().rev().nth(1).is_none_or(|before| before == "idle, ready"), "{said:?}");
    }

    let set = set(&h);
    assert_eq!(set[set.len() - 2..], ["gemini-4-neon", "high"], "it's set back");
    assert!(prompted(&h).is_empty());
    agent.stop().await;
}

/// A Stop drops whatever was being asked. The process has been replaced or is still there, never gone unsaid.
#[tokio::test]
async fn a_change_of_mode_nobody_waits_for_still_ends_with_a_process() {
    let (mut h, agent) = open(&json!([{"on": "session/prompt", "actions": [end()]}])).await;
    let first = agent.pid();
    let plan = Settings { mode: Some(crate::antigravity::claims::plan()), ..Settings::default() };
    assert!(waits(agent.control(&Control::Change(plan))).await);

    agent.hand_off(&prompt("a")).await.unwrap();

    until(&mut h, "a accepted").await;
    assert_ne!(agent.pid(), first);
    agent.stop().await;
}

#[tokio::test]
async fn a_cancel_that_leaves_a_schedule_says_that_it_may_go_on() {
    let schedule = super::super::harness::update(&json!({"sessionUpdate": "tool_call", "toolCallId": "cron",
        "name": "schedule", "status": "in_progress", "args": {"CronExpression": "* * * * *", "Prompt": "check"}}));
    let (mut h, agent) = open(&json!([{"on": "session/prompt", "actions": [schedule, end()]}])).await;
    agent.hand_off(&prompt("a")).await.unwrap();
    until(&mut h, "idle, ready").await;

    let cancelled = agent.cancel().await;

    assert!(matches!(cancelled, Err(AgentError::Failed(_))), "{cancelled:?}");
    agent.stop().await;
}
