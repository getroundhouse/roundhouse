#![cfg(test)]
use serde_json::json;

use super::partly_taken::{give, open as connected};
use super::script::{asked, echo, heard, open, others, prompt, refusal, started, until, with};
use crate::codex::tests::harness::Harness;
use crate::jsonrpc::REPLY_WAIT;
use crate::{AgentProcess, NotHandedOff};

#[tokio::test]
async fn only_a_matching_echo_before_a_crash_confirms_a_written_prompt() {
    for (actions, expected) in [
        (json!(["exit"]), &["exited"][..]),
        (json!([started("one"), echo("one", "another"), "exit"]), &["begin working, ready", "exited"]),
        (json!([started("one"), echo("one", "a"), "exit"]), &["begin working, ready", "a accepted", "exited"]),
    ] {
        let (mut h, agent) = open(&json!([{"on":"turn/start","actions":actions}])).await;

        agent.hand_off(&prompt("a")).await.unwrap();

        assert_eq!(until(&mut h, "exited").await, expected);
        assert_eq!(asked(&h), ["turn/start"]);
        assert_eq!(agent.hand_off(&prompt("b")).await, Err(NotHandedOff::Gone));
    }
}

#[tokio::test(start_paused = true)]
async fn a_late_reply_or_echo_can_confirm_a_prompt_but_cant_make_it_unknown_twice() {
    for failed in [false, true] {
        let (mut codex, mut said) = connected(false).await;
        let giving = give(&codex, with(&others(), "a")).await;
        let request = codex.read().await;
        tokio::time::advance(REPLY_WAIT).await;
        giving.await.unwrap().unwrap();
        assert_eq!(heard(&mut said, "a unknown").await, ["a unknown"]);
        assert!(!codex.shared.run.requested());

        if failed {
            let mut error = refusal(-32603, "failed to submit turn input");
            error["id"] = request["id"].clone();
            codex.say(error).await;
            codex.say(started("one")).await;
            assert_eq!(heard(&mut said, "begin working, ready").await, ["begin working, ready"]);
            codex.say(echo("one", "a")).await;
        } else {
            codex.answer(&request).await;
        }

        let accepted = heard(&mut said, "a accepted").await;
        let phase = if failed { "during" } else { "begin" };
        assert_eq!(accepted, [format!("{phase} working, ready, gpt-6-sol at High"), "a accepted".into()]);
    }
}

#[tokio::test(start_paused = true)]
async fn an_internal_error_or_an_empty_answer_releases_the_sender_and_reports_uncertainty_once() {
    for mut answer in [refusal(-32603, "failed to submit"), json!({})] {
        let (mut codex, mut said) = connected(false).await;
        let giving = give(&codex, prompt("a")).await;
        answer["id"] = codex.read().await["id"].clone();
        let now = tokio::time::Instant::now();
        codex.say(answer).await;
        assert_eq!(heard(&mut said, "a unknown").await, ["a unknown"]);
        waiting::task::for_signal("the sender to return", giving).await.unwrap().unwrap();
        assert_eq!(tokio::time::Instant::now(), now);

        tokio::time::advance(REPLY_WAIT).await;
        codex.shared.run.exit(None, Some(15), Vec::new(), true).await;
        assert_eq!(heard(&mut said, "exited").await, ["exited"]);
    }
}

#[tokio::test]
async fn a_broken_input_pipe_leaves_the_prompt_unknown() {
    let rules = json!([{"on":"thread/start","actions":[{"result":{"thread":{"id":"thread"}}}, "close-input"]}]);
    let mut h = Harness::new(&rules);
    let agent = h.started().await;
    until(&mut h, "test/ready").await;

    agent.hand_off(&prompt("a")).await.unwrap();

    until(&mut h, "a unknown").await;
    assert!(!agent.is_gone(), "the worker decides whether to end it");
    agent.stop().await;
}
