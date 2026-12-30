#![cfg(test)]
use protocol::capability::conversation::{HistoryItem, Start};
use protocol::prompt::PromptFrom;
use serde_json::json;
use tokio::time::Instant;

use super::script::{answer, chunk, end, open, prompt, prompted, record, refusal, until};
use crate::antigravity::tests::harness::Harness;
use crate::testing::Asking as _;
use crate::{AgentOptions, AgentProcess as _, NotHandedOff};

#[tokio::test]
async fn a_prompt_is_accepted_once_agy_records_it_rather_than_once_its_written() {
    let (mut h, agent) = open(&json!([{"on": "session/prompt", "actions": []}])).await;

    agent.hand_off(&prompt("a")).await.unwrap();
    h.request("session/prompt").await;
    assert!(agent.shared.state.lock().handoff.is_some());
    record(&h, 0);

    assert_eq!(until(&mut h, "a accepted").await, ["begin working, ready", "a accepted"]);
    agent.stop().await;
    assert_eq!(until(&mut h, "exited").await, ["exited"], "accepted once");
}

#[tokio::test]
async fn an_answer_confirms_a_prompt_with_no_record_of_it_and_the_turn_ends_after_that() {
    let (mut h, agent) = open(&json!([{"on": "session/prompt", "actions": [chunk(1, "Hello"), end()]}])).await;

    agent.hand_off(&prompt("a")).await.unwrap();

    let said = until(&mut h, "idle, ready").await;
    assert_eq!(
        said,
        [
            "begin working, ready",
            "during working, not ready",
            "a accepted",
            "turn ended: Success on gemini-4-neon",
            "idle, ready"
        ]
    );
    agent.stop().await;
}

#[tokio::test]
async fn a_refused_prompt_is_rejected_without_a_turn_and_the_next_can_go() {
    let rules = json!([
        {"on": "session/prompt", "at": 1, "actions": [refusal(-32602, "bad image")]},
        {"on": "session/prompt", "at": 2, "actions": [end()]},
    ]);
    let (mut h, agent) = open(&rules).await;

    agent.hand_off(&prompt("a")).await.unwrap();
    assert_eq!(until(&mut h, "a rejected: bad image").await, ["a rejected: bad image"]);

    agent.hand_off(&prompt("b")).await.unwrap();
    assert_eq!(
        until(&mut h, "idle, ready").await,
        ["idle, not ready", "b accepted", "turn ended: Success on gemini-4-neon", "idle, ready"]
    );
    agent.stop().await;
}

#[tokio::test]
async fn an_interrupt_before_the_first_record_waits_for_the_reply_without_opening_a_turn() {
    let bad_image = json!({"jsonrpc": "2.0", "id": 6, "error": {"code": -32602, "message": "bad image"}});
    for (response, expected) in [
        (answer(6, "cancelled"), vec!["idle, not ready", "a accepted", "turn ended: Cancelled", "idle, ready"]),
        (bad_image, vec!["idle, not ready", "idle, ready", "a rejected: bad image"]),
    ] {
        let rules = json!([{"on": "session/cancel", "actions": [response]}]);
        let (mut h, agent) = open(&rules).await;
        agent.hand_off(&prompt("a")).await.unwrap();

        agent.cancel().await.unwrap();

        assert_eq!(until(&mut h, expected.last().unwrap()).await, expected);
        agent.stop().await;
        assert_eq!(until(&mut h, "exited").await, ["exited"]);
    }
}

#[tokio::test]
async fn an_internal_error_leaves_a_prompt_unknown_unless_agy_had_recorded_it() {
    for recorded in [false, true] {
        let rules = json!([{"on": "session/prompt", "actions": ["hold-while held", refusal(-32603, "quota")]}]);
        let (mut h, agent) = open(&rules).await;
        std::fs::write(h.room.path().join("held"), "").unwrap();
        agent.hand_off(&prompt("a")).await.unwrap();
        if recorded {
            record(&h, 0);
        }
        std::fs::remove_file(h.room.path().join("held")).unwrap();

        if recorded {
            let said = until(&mut h, "idle, ready").await;
            assert_eq!(said[..2], ["begin working, ready", "a accepted"]);
            assert!(said.contains(&"turn ended: Error on gemini-4-neon".into()), "{said:?}");
        } else {
            assert_eq!(until(&mut h, "a unknown").await, ["a unknown"]);
            record(&h, 0);
            assert_eq!(until(&mut h, "a accepted").await, ["a accepted"]);
        }
        agent.stop().await;
    }
}

#[tokio::test]
async fn late_confirmation_after_an_error_leaves_the_next_wakeup_interruptible() {
    let rules = json!([{"on": "session/prompt", "actions": [
        chunk(1, "Starting."), refusal(-32603, "quota"), chunk(3, "A task woke me.")
    ]}]);
    let (mut h, agent) = open(&rules).await;
    agent.hand_off(&prompt("a")).await.unwrap();
    assert_eq!(
        until(&mut h, "idle, ready").await,
        [
            "begin working, ready",
            "during working, not ready",
            "a unknown",
            "turn ended: Error on gemini-4-neon",
            "idle, ready"
        ]
    );
    assert_eq!(until(&mut h, "begin working, ready").await, ["begin working, ready"]);

    record(&h, 0);
    assert_eq!(until(&mut h, "a accepted").await, ["a accepted"]);
    agent.cancel().await.unwrap();

    assert_eq!(
        until(&mut h, "idle, ready").await,
        ["during working, not ready", "turn ended: Cancelled on gemini-4-neon", "idle, ready"]
    );
    agent.stop().await;
}

#[tokio::test]
async fn a_prompt_agy_shows_nothing_of_is_unknown_once_and_can_still_be_accepted() {
    let (mut h, agent) = open(&json!([{"on": "session/prompt", "actions": []}])).await;
    agent.hand_off(&prompt("a")).await.unwrap();
    agent.shared.state.lock().handoff.as_mut().unwrap().unknown_at = Some(Instant::now());

    assert_eq!(until(&mut h, "a unknown").await, ["a unknown"]);
    record(&h, 0);
    assert_eq!(until(&mut h, "a accepted").await, ["begin working, ready", "a accepted"]);
    agent.stop().await;
}

#[tokio::test]
async fn only_a_record_of_a_prompt_confirms_it_before_a_crash() {
    for recorded in [false, true] {
        let rules = json!([{"on": "session/prompt", "actions": ["hold-while held", "exit"]}]);
        let (mut h, agent) = open(&rules).await;
        std::fs::write(h.room.path().join("held"), "").unwrap();
        agent.hand_off(&prompt("a")).await.unwrap();
        if recorded {
            record(&h, 0);
        }
        std::fs::remove_file(h.room.path().join("held")).unwrap();

        let expected = ["begin working, ready", "a accepted", "exited"];
        assert_eq!(until(&mut h, "exited").await, expected[if recorded { 0 } else { 2 }..]);
        assert_eq!(agent.hand_off(&prompt("b")).await, Err(NotHandedOff::Gone));
    }
}

#[tokio::test]
async fn a_broken_input_pipe_leaves_the_prompt_unknown() {
    let rules = json!([{
        "on": "session/set_config_option", "at": 2,
        "actions": [{"result": {"configOptions": []}}, "close-input"]
    }]);
    let mut h = Harness::with_options(&rules, AgentOptions::default());
    let agent = h.started().await;
    until(&mut h, "test/ready").await;

    agent.hand_off(&prompt("a")).await.unwrap();

    until(&mut h, "a unknown").await;
    assert!(!agent.is_gone(), "the worker decides whether to end it");
    agent.stop().await;
}

#[tokio::test]
async fn a_lost_conversations_history_goes_with_the_first_prompt_agy_takes() {
    let rules = json!([
        {"on": "session/prompt", "at": 1, "actions": [refusal(-32602, "bad image")]},
        {"on": "session/prompt", "actions": [end()]},
    ]);
    let start = Start::Handoff { conversation: None, history: vec![HistoryItem::User { text: "plan".into() }] };
    let mut h = Harness::new(&rules, super::super::super::claims::full_access(), start);
    let agent = h.started().await;
    let sender = PromptFrom::Chat { chat: "author".into() }.agent_context(protocol::model::Seq::new(417));

    for (id, last) in [("a", "a rejected: bad image"), ("b", "idle, ready"), ("c", "idle, ready")] {
        let mut handoff = prompt(id);
        handoff.context = Some(sender.clone());
        handoff.prompt = handoff.prompt.said_out_loud();
        agent.hand_off(&handoff).await.unwrap();
        until(&mut h, last).await;
        // The launch says it's idle too.
        if last == "idle, ready" {
            assert!(agent.shared.state.lock().handoff.is_none());
        }
    }

    for (sent, (id, has_history)) in prompted(&h).iter().zip([("a", true), ("b", true), ("c", false)]) {
        let [context, spoken, text] = sent.as_slice() else { panic!("{sent:?}") };
        assert_eq!(context.contains("User: plan\nEnd of history.\n"), has_history, "{id}");
        assert!(context.ends_with(&sender));
        assert!(spoken.starts_with("(Roundhouse: the person said this out loud"), "{spoken}");
        assert_eq!(text, id);
    }
    agent.stop().await;
}
