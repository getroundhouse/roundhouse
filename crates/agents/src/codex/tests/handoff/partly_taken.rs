#![cfg(test)]
//! A prompt given to a Codex that has stopped taking what it's sent, through a pipe that holds less than any message.
use std::sync::Arc;

use protocol::capability::conversation::Start;
use serde_json::json;
use tokio::io::AsyncBufReadExt as _;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::script::{answers_and_ends, heard, others, prompt, refusal, started, with};
use crate::codex::handoff;
use crate::codex::tests::stalled_input::{Codex, JUST_BEFORE, starting};
use crate::jsonrpc::REPLY_WAIT;
use crate::{AgentOutput, Handoff, NotHandedOff, unattended};

/// Codex with its thread open and, if the next prompt is to steer, a turn running.
pub(in crate::codex::tests) async fn open(steering: bool) -> (Codex, mpsc::Receiver<AgentOutput>) {
    let (mut codex, starting, mut said) = starting(Start::New { conversation: None }, true);
    for sent in ["initialize", "initialized", "thread/start"] {
        assert_eq!(codex.take().await, sent);
    }
    starting.await.unwrap().unwrap();
    heard(&mut said, "idle, ready").await;
    if steering {
        let giving = give(&codex, prompt("first")).await;
        assert_eq!(codex.take().await, "turn/start");
        giving.await.unwrap().unwrap();
        heard(&mut said, "first accepted in one").await;
    }
    (codex, said)
}

/// Returns once it's being sent, so its time has started.
pub(super) async fn give(codex: &Codex, handoff: Handoff) -> JoinHandle<Result<(), NotHandedOff>> {
    let shared = Arc::clone(&codex.shared);
    let giving = unattended::begin(async move { handoff::give(&shared, &handoff).await });
    giving.await.expect_err("nothing has been taken")
}

/// Gives `a` and lets the time for it run out.
async fn unknown_at_the_limit(codex: &Codex, said: &mut mpsc::Receiver<AgentOutput>) {
    let by = Instant::now() + REPLY_WAIT;
    let giving = give(codex, prompt("a")).await;
    tokio::time::advance(JUST_BEFORE).await;
    assert!(!giving.is_finished());

    waiting::task::for_signal("the prompt's sender to be told", giving).await.unwrap().unwrap();

    assert_eq!(Instant::now(), by);
    assert_eq!(heard(said, "a unknown").await, ["a unknown"]);
}

/// Sends another message, which Codex can read only if it isn't taken as part of one before it.
async fn next_is_whole(codex: &mut Codex) {
    let shared = Arc::clone(&codex.shared);
    let sending = tokio::spawn(async move { shared.rpc.notify("next", json!({})).await });
    assert_eq!(codex.read().await, json!({"method":"next","params":{}}));
    sending.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_prompt_partly_taken_at_the_limit_is_unknown_once_and_can_still_be_taken_whole() {
    for (steering, method, taken) in [
        (false, "turn/start", &["running one, ready", "a accepted in one"][..]),
        (true, "turn/steer", &["a accepted in one"]),
    ] {
        let (mut codex, mut said) = open(steering).await;
        unknown_at_the_limit(&codex, &mut said).await;
        assert!(!codex.input.fill_buf().await.unwrap().is_empty(), "its start was sent");

        assert_eq!(codex.take().await, method);

        assert_eq!(heard(&mut said, "a accepted in one").await, taken);
        next_is_whole(&mut codex).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_prompt_codex_has_yet_to_read_changes_nothing_shown_or_counted_of_the_turn_it_runs() {
    for taken in [true, false] {
        let (mut codex, mut said) = open(false).await;
        let giving = give(&codex, with(&others(), "a")).await;
        codex.say(started("own")).await;
        assert_eq!(heard(&mut said, "running own, ready").await, ["running own, ready"]);

        tokio::time::advance(REPLY_WAIT).await;
        waiting::task::for_signal("the prompt's sender to be told", giving).await.unwrap().unwrap();
        for notification in answers_and_ends("own") {
            codex.say(notification).await;
        }

        let own = heard(&mut said, "idle, ready").await;
        assert_eq!(own, ["a unknown", "turn ended: Success on gpt-6-luna", "idle, ready"]);
        let request = codex.read().await;
        if taken {
            codex.answer(&request).await;
            let shown = heard(&mut said, "a accepted in one").await;
            assert_eq!(shown, ["running one, ready, gpt-6-sol at High", "a accepted in one"]);
            for notification in [&[started("one")][..], &answers_and_ends("one")].concat() {
                codex.say(notification).await;
            }
            let ended = heard(&mut said, "idle, ready, gpt-6-sol at High").await;
            assert_eq!(ended, ["turn ended: Success on gpt-6-sol", "idle, ready, gpt-6-sol at High"]);
        } else {
            let mut refused = refusal(-32600, "invalid thread settings override");
            refused["id"] = request["id"].clone();
            codex.say(refused).await;
            let rejected = "a rejected: invalid thread settings override";
            assert_eq!(heard(&mut said, rejected).await, [rejected]);
        }
        next_is_whole(&mut codex).await;
    }
}

#[tokio::test(start_paused = true)]
async fn one_limit_covers_a_prompt_and_its_answer() {
    for steering in [false, true] {
        for answered in [true, false] {
            let (mut codex, mut said) = open(steering).await;
            let by = Instant::now() + REPLY_WAIT;
            let giving = give(&codex, prompt("a")).await;
            tokio::time::advance(JUST_BEFORE).await;
            let request = codex.read().await;
            if !answered {
                waiting::task::for_signal("the prompt's sender to be told", giving).await.unwrap().unwrap();
                assert_eq!(Instant::now(), by, "not another limit from when it was sent");
                assert_eq!(heard(&mut said, "a unknown").await, ["a unknown"]);
            }

            codex.answer(&request).await;

            let heard = heard(&mut said, "a accepted in one").await;
            assert!(!heard.contains(&"a unknown".to_owned()), "{heard:?}");
            next_is_whole(&mut codex).await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_prompt_still_behind_another_message_at_the_limit_goes_after_it_and_leaves_it_whole() {
    let (mut codex, mut said) = open(false).await;
    codex.say(json!({"id":7,"method":"thread/unheard-of","params":{"threadId":"thread"}})).await;
    codex.input.fill_buf().await.unwrap();

    unknown_at_the_limit(&codex, &mut said).await;

    let refusal = codex.read().await;
    assert_eq!((&refusal["id"], &refusal["error"]["code"]), (&json!(7), &json!(-32601)));
    assert_eq!(codex.take().await, "turn/start");
    heard(&mut said, "a accepted in one").await;
    next_is_whole(&mut codex).await;
}

#[tokio::test(start_paused = true)]
async fn a_prompt_whose_sender_gives_up_partway_is_still_sent_whole() {
    let (mut codex, _said) = open(false).await;
    let giving = give(&codex, prompt("a")).await;
    codex.input.fill_buf().await.unwrap();

    giving.abort();
    assert!(giving.await.unwrap_err().is_cancelled());

    assert_eq!(codex.take().await, "turn/start");
    next_is_whole(&mut codex).await;
}
