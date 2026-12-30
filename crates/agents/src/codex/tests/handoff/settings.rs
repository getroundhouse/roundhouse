#![cfg(test)]
//! A prompt's own model, effort and speed, on a run launched with others.

use protocol::capability::settings::{Effort, Speed};
use protocol::model::AgentKind;
use protocol::prompt::ModelSelection;
use serde_json::{Value, json};

use super::script::{
    accepted, answers_and_ends, asked, echo, ended, final_answer, launched, open, others, prompt, refusal, requests,
    started, steered, until, with,
};
use crate::AgentProcess;
use crate::codex::tests::harness::Harness;

/// The settings of each request to start a turn.
fn starts(h: &Harness) -> Vec<Value> {
    let starts = requests(h).into_iter().filter(|request| request["method"] == "turn/start");
    let settings = starts.map(|request| {
        let params = &request["params"];
        json!({"model":params["model"],"effort":params["effort"],"speed":params["serviceTier"],
            "mode":params["collaborationMode"]["mode"],
            "modeModel":params["collaborationMode"]["settings"]["model"],
            "modeEffort":params["collaborationMode"]["settings"]["reasoning_effort"]})
    });
    settings.collect()
}

fn set_to(model: &str, effort: &str, speed: &str) -> Value {
    json!({"model":model,"effort":effort,"speed":speed,"mode":"default","modeModel":model,"modeEffort":effort})
}

#[tokio::test]
async fn an_idle_agent_starts_a_prompts_turn_with_its_settings_and_the_turn_then_takes_only_those() {
    for (order, second, expected) in [
        (
            "the reply first",
            [accepted("two"), started("two")],
            &["begin working, ready, gpt-6-sol at High", "b accepted"][..],
        ),
        (
            "the start first",
            [started("two"), accepted("two")],
            &["begin working, ready", "during working, ready, gpt-6-sol at High", "b accepted"],
        ),
    ] {
        let rules = json!([
            {"on":"turn/start","at":1,"actions":[accepted("one"), started("one"), ended("one")]},
            {"on":"turn/start","at":2,"actions":second},
            {"on":"turn/steer","actions":[steered("two")]},
        ]);
        let (mut h, agent) = open(&rules).await;
        agent.hand_off(&with(&launched(), "a")).await.unwrap();
        until(&mut h, "idle, ready").await;

        agent.hand_off(&with(&others(), "b")).await.unwrap();

        let said = until(&mut h, "b accepted").await;
        assert_eq!(said, expected, "{order}");
        assert_eq!(starts(&h), [set_to("gpt-6-luna", "low", "default"), set_to("gpt-6-sol", "high", "fast")]);

        for different in [
            launched(),
            ModelSelection { model: launched().model, ..others() },
            ModelSelection { effort: Effort::Low, ..others() },
            ModelSelection { speed: Speed::Standard, ..others() },
        ] {
            agent.hand_off(&with(&different, "c")).await.unwrap();
            assert_eq!(until(&mut h, "c blocked").await, ["c blocked"], "{different:?}, with its reason already shown");
        }
        assert_eq!(asked(&h), ["turn/start", "turn/start"]);
        agent.hand_off(&with(&others(), "d")).await.unwrap();
        assert_eq!(until(&mut h, "d accepted").await, ["d accepted"]);
        assert_eq!(asked(&h), ["turn/start", "turn/start", "turn/steer"]);
        agent.stop().await;
        assert_eq!(requests(&h).iter().filter(|request| request["method"] == "thread/start").count(), 1);
    }
}

#[tokio::test]
async fn each_turn_is_shown_and_counted_with_what_it_runs_with_when_one_of_codexs_own_crosses_a_start() {
    let own = [&[started("own")][..], &answers_and_ends("own")].concat();
    for accepted_by_codex in [true, false] {
        let mut actions = own.clone();
        if accepted_by_codex {
            actions.extend([started("one"), accepted("one")]);
            actions.extend(answers_and_ends("one"));
        } else {
            actions.push(refusal(-32600, "invalid thread settings override"));
        }
        let (mut h, agent) = open(&json!([
            {"on":"turn/start","at":1,"actions":actions},
            {"on":"turn/start","at":2,"actions":[accepted("two"), started("two")]},
        ]))
        .await;

        agent.hand_off(&with(&others(), "a")).await.unwrap();

        let crossing = ["begin working, ready", "turn ended: Success on gpt-6-luna", "idle, ready"];
        assert_eq!(until(&mut h, "idle, ready").await, crossing);
        if accepted_by_codex {
            assert_eq!(
                until(&mut h, "idle, ready, gpt-6-sol at High").await,
                [
                    "begin working, ready",
                    "during working, ready, gpt-6-sol at High",
                    "a accepted",
                    "turn ended: Success on gpt-6-sol",
                    "idle, ready, gpt-6-sol at High",
                ]
            );
        } else {
            let rejected = "a rejected: invalid thread settings override";
            assert_eq!(until(&mut h, rejected).await, [rejected]);
            agent.hand_off(&prompt("b")).await.unwrap();
            assert_eq!(until(&mut h, "b accepted").await, ["begin working, ready", "b accepted"]);
            assert_eq!(starts(&h)[1], set_to("gpt-6-luna", "low", "default"));
        }
        agent.stop().await;
    }
}

#[tokio::test]
async fn a_reroute_says_what_a_prompts_turn_ran_on_whichever_side_of_the_answer_it_comes() {
    let rerouted = json!({"method":"model/rerouted","params":{"threadId":"thread","turnId":"one",
        "fromModel":"gpt-6-sol","toModel":"gpt-6-terra","reason":"other"}});
    for opening in [
        [started("one"), accepted("one"), rerouted.clone()],
        [started("one"), rerouted.clone(), accepted("one")],
        [started("one"), echo("one", "a"), rerouted],
    ] {
        let actions = [&opening[..], &answers_and_ends("one")].concat();
        let (mut h, agent) = open(&json!([{"on":"turn/start","actions":actions}])).await;

        agent.hand_off(&with(&others(), "a")).await.unwrap();

        until(&mut h, "a accepted").await;
        until(&mut h, "turn ended: Success on gpt-6-terra").await;
        agent.stop().await;
    }
}

#[tokio::test]
async fn a_prompt_codex_took_after_failing_to_say_so_runs_with_its_own_settings() {
    let failed = refusal(-32603, "failed to submit turn input");
    let actions = [&[failed, started("one"), echo("one", "a")][..], &answers_and_ends("one")].concat();
    let (mut h, agent) = open(&json!([{"on":"turn/start","actions":actions}])).await;

    agent.hand_off(&with(&others(), "a")).await.unwrap();

    let said = until(&mut h, "a accepted").await;
    let taken = ["during working, ready, gpt-6-sol at High", "a accepted"];
    assert_eq!(
        said,
        [["a unknown", "begin working, ready"], taken].concat(),
        "the turn alone doesn't say it was taken"
    );
    let after = until(&mut h, "idle, ready, gpt-6-sol at High").await;
    assert_eq!(after, ["turn ended: Success on gpt-6-sol", "idle, ready, gpt-6-sol at High"]);
    agent.stop().await;
}

#[tokio::test]
async fn settings_a_whole_turn_ran_with_are_kept_when_its_start_is_only_then_answered() {
    let actions = [started("one"), ended("one"), accepted("one")];
    let (mut h, agent) = open(&json!([{"on":"turn/start","at":1,"actions":actions},
        {"on":"turn/start","at":2,"actions":[accepted("two"), started("two")]}]))
    .await;

    agent.hand_off(&with(&others(), "a")).await.unwrap();
    assert_eq!(
        until(&mut h, "a accepted").await,
        ["begin working, ready", "turn ended: Success", "idle, ready", "idle, ready, gpt-6-sol at High", "a accepted"]
    );

    agent.hand_off(&prompt("b")).await.unwrap();
    let said = until(&mut h, "b accepted").await;
    assert_eq!(said, ["begin working, ready, gpt-6-sol at High", "b accepted"]);
    agent.stop().await;
}

#[tokio::test]
async fn a_turn_that_follows_a_prompts_before_its_answer_is_read_is_counted_with_the_prompts_settings() {
    for confirmation in [accepted("one"), echo("one", "a")] {
        let actions = [
            started("one"),
            ended("one"),
            started("own"),
            final_answer("own", false),
            confirmation,
            final_answer("own", true),
            ended("own"),
        ];
        let (mut h, agent) = open(&json!([{"on":"turn/start","actions":actions}])).await;

        agent.hand_off(&with(&others(), "a")).await.unwrap();

        assert_eq!(
            until(&mut h, "idle, ready, gpt-6-sol at High").await,
            [
                "begin working, ready",
                "turn ended: Success",
                "idle, ready",
                "begin working, ready",
                "during working, not ready",
                "during working, not ready, gpt-6-sol at High",
                "a accepted",
                "during working, ready, gpt-6-sol at High",
                "turn ended: Success on gpt-6-sol",
                "idle, ready, gpt-6-sol at High"
            ]
        );
        agent.stop().await;
    }
}

#[tokio::test]
async fn a_prompt_this_run_can_never_be_set_for_is_rejected_without_asking_codex() {
    let (mut h, agent) = open(&json!([{"on":"turn/start","actions":[accepted("one"), started("one")]}])).await;
    for (selection, why) in [
        (
            ModelSelection { agent: AgentKind::Claude, ..launched() },
            "a rejected: The prompt is for another agent, and Codex is still running",
        ),
        (
            ModelSelection { effort: Effort::Unknown, ..launched() },
            "a rejected: this build has no name for that effort, so the agent can't use it. Update Roundhouse, or \
             choose another level",
        ),
        (
            ModelSelection { speed: Speed::Unknown, ..launched() },
            "a rejected: Codex can't use the prompt's speed, which this build doesn't know",
        ),
    ] {
        agent.hand_off(&with(&selection, "a")).await.unwrap();
        assert_eq!(until(&mut h, why).await, [why]);
    }
    assert!(asked(&h).is_empty());

    agent.hand_off(&with(&launched(), "b")).await.unwrap();
    assert_eq!(until(&mut h, "b accepted").await, ["begin working, ready", "b accepted"]);
    agent.stop().await;
}
