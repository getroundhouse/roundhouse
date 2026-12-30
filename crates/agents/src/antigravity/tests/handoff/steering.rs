#![cfg(test)]
use std::sync::Arc;

use protocol::event::{ContentBlock, EventBody};
use protocol::worker::executions::Intent;
use serde_json::{Value, json};

use super::script::{answer, chunk, end, open, prompt, record, refusal, until};
use crate::antigravity::running::AntigravityProcess;
use crate::antigravity::tests::harness::{Harness, append_transcript};
use crate::testing::Asking as _;
use crate::{AgentOutput, AgentProcess as _, ExecutionReport, HandoffOutcome};

/// The answers and accepted prompts of a turn, in order, and what it ends with.
async fn answers(h: &mut Harness) -> Vec<String> {
    let mut said = Vec::new();
    loop {
        match h.next().await {
            AgentOutput::Event { body: EventBody::Assistant { blocks, .. }, .. } => {
                said.extend(blocks.iter().filter_map(|block| match block {
                    ContentBlock::Text { text, .. } => Some(text.trim().to_owned()),
                    ContentBlock::Thinking { .. }
                    | ContentBlock::Call { .. }
                    | ContentBlock::CallResult { .. }
                    | ContentBlock::Image { .. }
                    | ContentBlock::Unknown => None,
                }));
            }
            AgentOutput::Execution(ExecutionReport::Handoff { prompt, outcome: HandoffOutcome::Accepted }) => {
                said.push(format!("{prompt} accepted"));
            }
            AgentOutput::Event { body: EventBody::TurnEnded { outcome, result, .. }, .. } => {
                said.push(format!("{outcome:?}: {}", result.unwrap_or_default().trim()));
                return said;
            }
            AgentOutput::Execution(other) => panic!("unexpected transition while steering: {other:?}"),
            AgentOutput::Event { .. }
            | AgentOutput::Delta(_)
            | AgentOutput::Retrying(_)
            | AgentOutput::Report(_)
            | AgentOutput::Exited { .. } => {}
        }
    }
}

/// `agy` answers the first prompt as the steer reaches it, long before the model gets the steer.
async fn steer(first: &str, actions: Value) -> (Harness, Arc<AntigravityProcess>) {
    let rules = json!([
        {"on": "session/prompt", "at": 1, "actions": [chunk(1, first)]},
        {"on": "session/prompt", "at": 2, "actions": actions},
    ]);
    let (mut h, agent) = open(&rules).await;
    std::fs::write(h.room.path().join("held"), "").unwrap();
    std::fs::write(h.room.path().join("first"), "").unwrap();
    agent.hand_off(&prompt("a")).await.unwrap();
    record(&h, 0);
    until(&mut h, "a accepted").await;

    agent.hand_off(&prompt("b")).await.unwrap();
    waiting::task::wait("the first prompt's answer", || agent.shared.state.lock().replaced.is_some()).await;
    assert!(agent.shared.state.lock().handoff.is_some(), "that answer says nothing of the steer");
    (h, agent)
}

fn record_answer(h: &Harness) {
    let answer = json!({"step_index": 1, "source": "MODEL", "type": "PLANNER_RESPONSE", "status": "DONE",
        "content": "First half, second half."});
    append_transcript(h.room.path(), &[answer]);
}

#[tokio::test]
async fn a_steer_is_accepted_once_the_model_gets_it_and_goes_between_the_two_answers() {
    for (first, before, after) in [
        ("First half", ", second half.", ""),
        ("First half", "", ", second half."),
        ("", "", "First half, second half."),
    ] {
        let actions = json!([
            answer(6, "end_turn"),
            chunk(1, before),
            "hold-while first",
            chunk(1, after),
            "hold-while held",
            chunk(3, "\n\nSteered."),
            end()
        ]);
        let (mut h, agent) = steer(first, actions).await;
        if !before.is_empty() {
            waiting::task::wait("the last chunk of the first answer", || {
                agent.shared.state.lock().streaming_text.as_ref().is_some_and(|(_, text)| text.ends_with(before))
            })
            .await;
        }

        let cursor = || agent.shared.state.lock().transcript.as_ref().unwrap().inputs_from;
        let start = cursor();
        record_answer(&h);
        if first.is_empty() {
            // The answer and the steer can reach the transcript watcher in separate reads.
            waiting::task::wait("the completed answer in the transcript", || cursor() > start).await;
        }
        record(&h, 2);
        waiting::task::wait("the steer's record to be read", || agent.shared.state.lock().unrecorded.is_empty()).await;
        std::fs::remove_file(h.room.path().join("first")).unwrap();
        waiting::task::wait("the steer to be taken", || agent.shared.state.lock().handoff.is_none()).await;
        std::fs::remove_file(h.room.path().join("held")).unwrap();

        let said = answers(&mut h).await;
        assert_eq!(said, ["First half, second half.", "b accepted", "Steered.", "Success: Steered."]);
        assert_eq!(until(&mut h, "idle, ready").await, ["idle, ready"]);
        agent.stop().await;
    }
}

#[tokio::test]
async fn a_recorded_steer_is_accepted_even_if_stdout_omits_the_last_chunk() {
    for (next, finish) in [("Steered.", end()), ("", end()), ("", json!("exit"))] {
        let actions = json!([answer(6, "end_turn"), "hold-while held", chunk(3, next), finish]);
        let (mut h, agent) = steer("First half", actions).await;
        record_answer(&h);
        record(&h, 2);
        waiting::task::wait("the steer's record to be read", || agent.shared.state.lock().unrecorded.is_empty()).await;

        std::fs::remove_file(h.room.path().join("held")).unwrap();

        if finish == "exit" {
            assert_eq!(until(&mut h, "exited").await, ["b accepted", "exited"]);
        } else {
            let said = answers(&mut h).await;
            if next.is_empty() {
                assert_eq!(said, ["First half", "b accepted", "Success: First half"]);
            } else {
                assert_eq!(said, ["First half", "b accepted", "Steered.", "Success: Steered."]);
            }
            agent.stop().await;
        }
    }
}

#[tokio::test]
async fn a_refused_steer_leaves_the_turn_to_end_as_it_would_have() {
    let refused = json!({"jsonrpc": "2.0", "id": 7, "error": {"code": -32602, "message": "bad image"}});
    // The turn can also have ended by itself just before `agy` read the steer.
    for (actions, still_working) in [
        (json!([refused, chunk(1, "Done."), answer(6, "end_turn")]), true),
        (json!([chunk(1, "Done."), answer(6, "end_turn"), refused]), false),
    ] {
        let rules = json!([
            {"on": "session/prompt", "at": 1, "actions": [chunk(1, "")]},
            {"on": "session/prompt", "at": 2, "actions": actions},
        ]);
        let (mut h, agent) = open(&rules).await;
        agent.hand_off(&prompt("a")).await.unwrap();
        record(&h, 0);
        until(&mut h, "a accepted").await;

        agent.hand_off(&prompt("b")).await.unwrap();

        let said = until(&mut h, "idle, ready").await;
        let expected = [
            "during working, not ready",
            "b rejected: bad image",
            "turn ended: Success on gemini-4-neon",
            "idle, ready",
        ];
        assert_eq!(said, expected[usize::from(still_working)..]);
        agent.stop().await;
    }
}

#[tokio::test]
async fn output_before_a_refused_prompt_is_a_wakeup_that_can_still_be_steered() {
    let rules = json!([
        {"on": "session/prompt", "at": 1, "actions": [chunk(1, "Waking."), refusal(-32602, "bad image")]},
        {"on": "session/prompt", "at": 2, "actions": [chunk(3, "Steered."), end()]},
    ]);
    let (mut h, agent) = open(&rules).await;
    agent.hand_off(&prompt("a")).await.unwrap();
    assert_eq!(until(&mut h, "a rejected: bad image").await, ["begin working, ready", "a rejected: bad image"]);

    let mut separate = prompt("queued");
    separate.intent = Intent::SeparateTurn;
    agent.hand_off(&separate).await.unwrap();
    agent.hand_off(&prompt("b")).await.unwrap();

    assert_eq!(
        until(&mut h, "idle, ready").await,
        [
            "queued blocked",
            "during working, not ready",
            "b accepted",
            "turn ended: Success on gemini-4-neon",
            "idle, ready"
        ]
    );
    agent.stop().await;
}

/// `agy` keeps a cancelled steer, and records it only as the next prompt arrives.
#[tokio::test]
async fn a_cancelled_steer_is_accepted_and_its_late_record_isnt_taken_for_the_next_prompts() {
    let rules = json!([
        {"on": "session/prompt", "at": 2, "actions": [answer(6, "end_turn")]},
        {"on": "session/cancel", "actions": [answer(7, "cancelled")]},
    ]);
    let (mut h, agent) = open(&rules).await;
    agent.hand_off(&prompt("a")).await.unwrap();
    record(&h, 0);
    until(&mut h, "a accepted").await;
    agent.hand_off(&prompt("b")).await.unwrap();

    agent.cancel().await.unwrap();

    let said = until(&mut h, "idle, ready").await;
    assert_eq!(said, ["during working, not ready", "b accepted", "turn ended: Cancelled", "idle, ready"]);

    agent.hand_off(&prompt("c")).await.unwrap();
    record(&h, 3);
    waiting::task::wait("the steer's record to be read", || agent.shared.state.lock().unrecorded.len() == 1).await;
    assert!(agent.shared.state.lock().handoff.is_some());
    record(&h, 4);
    assert_eq!(until(&mut h, "c accepted").await, ["begin working, ready", "c accepted"]);
    agent.stop().await;
}

/// The first answer counts what its own requests took, and the last only those since.
#[tokio::test]
async fn a_steered_turn_counts_what_both_answers_took() {
    let took = |input: u64| json!({"stopReason": "end_turn", "usage": {"inputTokens": input, "outputTokens": 1}});
    let rules = json!([
        {"on": "session/prompt", "at": 2, "actions": [
            {"jsonrpc": "2.0", "id": 6, "result": took(100)}, chunk(3, "Done."), {"result": took(30)}
        ]},
    ]);
    let (mut h, agent) = open(&rules).await;
    agent.hand_off(&prompt("a")).await.unwrap();
    record(&h, 0);
    until(&mut h, "a accepted").await;
    agent.hand_off(&prompt("b")).await.unwrap();

    let input: Value = loop {
        if let AgentOutput::Event { body: EventBody::TurnEnded { tokens, .. }, .. } = h.next().await {
            break tokens.map(|tokens| tokens.input_tokens).into();
        }
    };
    assert_eq!(input, 130);
    agent.stop().await;
}
