#![cfg(test)]
use agents::{Activity, AgentOutput};
use protocol::event::TurnOutcome;
use protocol::worker::executions::{PromptFailure, WorkerEvent};
use serde_json::json;

use super::cancelling::{SlowChat, begin, during};
use super::harness::{Chat, accepted, ended, started};
use crate::execution::Fact;

#[tokio::test]
async fn a_failed_launch_fails_its_prompt_before_the_execution_looks_idle_and_the_next_prompt_starts_another() {
    let mut chat = Chat::new(&json!([
        {"on":"thread/start","at":1,"actions":[{"error":{"code":-32600,"message":"no such model"}}]},
        {"on":"turn/start","actions":[accepted("one"), started("one")]},
    ]))
    .await;
    chat.deliver("a", 1);

    let mut read = Vec::new();
    let cause = loop {
        let fact = chat.next().await;
        if let Fact::Event(WorkerEvent::PromptFailed { failure: PromptFailure::Launch(cause), .. }) = fact {
            break cause;
        }
        read.extend(super::harness::in_words(&fact));
    };

    assert!(cause.contains("no such model"), "{cause}");
    assert_eq!(read, ["starting, run 1 launching"]);
    assert_eq!(chat.until("idle, ready").await, ["idle, ready"]);
    chat.hub.stop().unwrap();
    assert_eq!(chat.until("stopped").await, ["stopped"]);
    chat.deliver("b", 2);
    assert_eq!(
        chat.until("b accepted").await,
        ["starting, run 2 launching", "starting, run 2", "running 1, ready, run 2", "b accepted"],
        "no exit is made up for a run that never started"
    );
}

#[tokio::test]
async fn an_agent_that_crashes_while_idle_says_so_and_the_next_prompt_starts_a_new_run() {
    let mut chat = Chat::new(&json!([
        {"on":"turn/start","at":1,"actions":[
            accepted("one"), started("one"), ended("one", "completed"), "hold-while idle", "exit"
        ]},
        {"on":"turn/start","at":2,"actions":[accepted("two"), started("two")]},
    ]))
    .await;
    chat.hold("idle");
    chat.deliver("a", 1);
    chat.until("idle, ready, run 1").await;

    chat.release("idle");
    assert_eq!(chat.until("idle, ready").await, ["run 1 exited", "idle, ready"]);
    chat.deliver("b", 2);

    let read = chat.until("b accepted").await;
    assert_eq!(read, ["starting, run 2 launching", "starting, run 2", "running 1, ready, run 2", "b accepted"]);
}

fn exited() -> AgentOutput {
    AgentOutput::Exited { code: Some(1), signal: None, stderr_tail: vec!["out of memory".into()], requested: false }
}

#[tokio::test]
async fn an_agent_that_exits_before_its_first_prompt_is_written_failed_to_launch() {
    let SlowChat { mut chat, output, starts, .. } = SlowChat::starting().await;
    starts.open();
    output.send(exited()).await.unwrap();

    let mut read = Vec::new();
    while read.last().map(String::as_str) != Some("idle, ready") {
        let fact = chat.next().await;
        if let Fact::Event(WorkerEvent::PromptFailed { failure: PromptFailure::Launch(cause), .. }) = &fact {
            assert!(cause.contains("out of memory"), "{cause}");
        }
        read.extend(super::harness::in_words(&fact));
    }

    assert_eq!(
        read,
        ["starting, run 1 launching", "starting, run 1", "a failed to launch", "run 1 exited", "idle, ready"]
    );
}

fn succeeded() -> AgentOutput {
    AgentOutput::event(protocol::fixtures::turn_ended(TurnOutcome::Success), None)
}

#[tokio::test]
async fn an_exit_between_a_turns_end_and_idle_cut_nothing_short_and_one_in_the_next_turn_did() {
    let ended = [begin(), succeeded(), during(Activity::Working)];
    let next = [begin(), succeeded(), begin()];
    for (said, exit) in [(ended, "run 1 exited"), (next, "run 1 exited mid-turn")] {
        let SlowChat { mut chat, output, .. } = SlowChat::idle(Ok(())).await;

        for said in said {
            output.send(said).await.unwrap();
        }
        output.send(exited()).await.unwrap();

        let read = chat.until("idle, ready").await;
        let mut expected = vec!["running 1, ready, run 1", "1 ended: Success"];
        if exit == "run 1 exited mid-turn" {
            expected.push("running 2, ready, run 1");
        }
        expected.extend([exit, "idle, ready"]);
        assert_eq!(read, expected);
    }
}

#[tokio::test]
async fn an_unnamed_start_and_a_native_continuation_share_one_number() {
    let mut slow = SlowChat::idle(Ok(())).await;
    slow.begin().await;
    slow.during(Activity::WaitingApproval).await;
    slow.during(Activity::Working).await;
    slow.output.send(succeeded()).await.unwrap();
    slow.begin().await;

    assert_eq!(
        slow.chat.until("running 2, ready, run 1").await,
        [
            "running 1, ready, run 1",
            "asking in 1, ready, run 1",
            "running 1, ready, run 1",
            "1 ended: Success",
            "running 2, ready, run 1",
        ]
    );
}
