#![cfg(test)]
//! Something asked of an agent besides a prompt or a Stop.

use agents::{AgentOutput, ExecutionReport, HandoffOutcome};
use protocol::capability::Control;
use protocol::capability::conversation::Start;
use protocol::fixtures::allow_once;
use protocol::model::{RunId, Seq};
use protocol::worker::sessions::Compaction;
use serde_json::{Value, json};
use waiting::Gate;

use super::cancelling::{SlowChat, notified};
use super::harness::{Chat, codex, ended, launching, started};
use crate::session::Launch;
use crate::session::lane::{Asked, Question};

fn asks(run: u64, control: Control) -> Asked {
    let question = Some(Question { control: Box::new(control.clone()), tool_servers: None });
    Asked { id: "c".into(), run: RunId::new(run), launch: None, question, repeated: Some(Box::new(control)) }
}

fn starts(launch: Launch) -> Asked {
    Asked { id: "c".into(), run: launch.run, launch: Some(launching(launch)), question: None, repeated: None }
}

fn allows() -> Control {
    Control::Decide { approval: "q".into(), decision: allow_once() }
}

fn sets_a_goal() -> Control {
    Control::SetGoal { objective: "Fix the build".into(), budget_tokens: None }
}

#[tokio::test(start_paused = true)]
async fn an_approval_is_answered_while_the_prompt_that_waits_on_it_has_no_answer() {
    let mut slow = SlowChat::idle(Ok(())).await;
    slow.chat.deliver("b", 2);
    waiting::task::for_signal("the agent to be sent it", slow.offered.notified()).await;
    slow.chat.hub.control(asks(1, allows())).unwrap();
    waiting::task::for_signal("the agent to be asked", slow.asked_to_cancel.notified()).await;
    slow.cancels.open();
    assert_eq!(slow.chat.until("c on run 1: Done").await, ["c on run 1: Done"]);

    let outcome = HandoffOutcome::Accepted { turn: Some("one".into()) };
    let taken = AgentOutput::Execution(ExecutionReport::Handoff { prompt: "b".into(), outcome });
    slow.output.send(taken).await.unwrap();
    slow.chat.until("b accepted in one").await;
}

#[tokio::test(start_paused = true)]
async fn stop_waits_for_the_answer_to_a_goal_then_ends_the_agent_since_a_cancel_could_miss_its_turn() {
    let mut slow = SlowChat::idle(Ok(())).await;
    slow.chat.hub.control(asks(1, sets_a_goal())).unwrap();
    waiting::task::for_signal("the agent to be asked", slow.asked_to_cancel.notified()).await;
    slow.chat.hub.stop().unwrap();
    slow.has_said_nothing().await;
    slow.cancels.open();
    slow.is_told_to_exit().await;
    assert!(!notified(&slow.asked_to_cancel));
    slow.exit(true).await;
    let read = slow.chat.until("stopped").await;
    assert_eq!(read, ["c on run 1: Done", "terminating, run 1", "run 1 exited as asked", "idle, ready", "stopped"]);
}

#[tokio::test(start_paused = true)]
async fn an_agent_whose_answer_a_stop_cut_short_is_asked_and_given_nothing_more_and_ended() {
    let mut slow = SlowChat::idle(Ok(())).await;
    slow.chat.hub.control(asks(1, allows())).unwrap();
    waiting::task::for_signal("the agent to be asked", slow.asked_to_cancel.notified()).await;
    slow.chat.deliver("b", 2);
    slow.chat.hub.stop().unwrap();
    tokio::task::yield_now().await;

    slow.call_runs_out().await;

    // It would answer a Cancel at once.
    slow.cancels.open();
    slow.exit(true).await;
    let read = slow.chat.until("stopped").await;
    assert_eq!(read[0], "idle, run 1", "it isn't shown as ready");
    assert!(read[1].starts_with("c on run 1: Unconfirmed"), "{read:?}");
    let ended = ["b blocked", "terminating, run 1", "run 1 exited as asked", "idle, ready", "stopped"];
    assert_eq!(read[2..], ended);
    assert!(!notified(&slow.asked_to_cancel) && !notified(&slow.offered));
}

#[tokio::test(start_paused = true)]
async fn whats_asked_behind_a_handoff_a_stop_cut_short_never_reaches_the_agent() {
    let mut slow = SlowChat::idle_with_answer(Ok(()), Gate::closed()).await;
    slow.chat.deliver("b", 2);
    waiting::task::for_signal("the agent to be sent it", slow.offered.notified()).await;
    slow.chat.hub.control(asks(1, allows())).unwrap();
    slow.chat.hub.stop().unwrap();
    tokio::task::yield_now().await;

    slow.call_runs_out().await;

    slow.exit(true).await;
    let read = slow.chat.until("stopped").await;
    let ended = ["terminating, run 1", "run 1 exited as asked", "b unconfirmed", "idle, ready", "stopped"];
    assert_eq!(read, [&["b unsettled", "idle, run 1", "c on run 1: Gone"][..], &ended].concat());
    assert!(!notified(&slow.asked_to_cancel));
}

#[tokio::test(start_paused = true)]
async fn whats_asked_of_a_run_that_has_gone_is_never_put_to_another() {
    let mut slow = SlowChat::idle(Ok(())).await;
    slow.chat.hub.control(asks(9, allows())).unwrap();
    assert_eq!(slow.chat.until("c on run 9: Gone").await, ["c on run 9: Gone"]);
    assert!(!notified(&slow.asked_to_cancel));
}

#[tokio::test]
async fn an_agent_can_start_with_no_prompt_and_says_why_if_it_cant() {
    let mut chat = Chat::new(&json!([])).await;
    let failing = Launch::new(RunId::new(1), super::harness::selection(), |_, _| {
        Box::pin(async { Err(agents::AgentError::Refused("no such program".into())) })
    });
    chat.hub.control(starts(failing)).unwrap();
    let read = chat.until("idle, ready").await;
    assert_eq!(read[0], "starting, run 1 launching");
    assert!(read[1].starts_with("c on run 1: Refused") && read[1].contains("no such program"), "{read:?}");

    let launch = codex(chat.room.path(), RunId::new(2), Start::New { conversation: None });
    chat.hub.control(starts(launch)).unwrap();
    let read = chat.until("idle, ready, run 2").await;
    assert!(read.contains(&"c on run 2: Done".to_owned()), "{read:?}");
    assert_eq!(chat.asked(), ["thread/start"]);
}

fn compacts(actions: &Value) -> Value {
    json!([
        {"on":"turn/start","actions":[super::harness::accepted("one"), started("one"), ended("one", "completed")]},
        {"on":"thread/compact/start","actions":actions},
    ])
}

#[tokio::test]
async fn a_compaction_is_accepted_as_its_turn_starts_and_rejected_if_the_agent_refuses_it() {
    let refusal = json!([{"error":{"code":-32600,"message":"nothing to compact"}}]);
    let taken = json!([{"result":{}}, started("two"), ended("two", "completed")]);
    for (actions, outcome) in [(taken, "b accepted in two"), (refusal, "b rejected")] {
        let mut chat = Chat::new(&compacts(&actions)).await;
        chat.deliver("a", 1);
        chat.until("idle, ready, run 1").await;
        let mut compacting = chat.delivery("b", 2);
        compacting.compaction = Some(Compaction { asked: Seq::new(3), keeping: None });
        chat.hub.deliver(compacting).unwrap();
        loop {
            let Some(said) = super::harness::in_words(&chat.next().await) else { continue };
            if said.starts_with("b ") {
                assert!(said.starts_with(outcome), "{said}");
                break;
            }
        }
    }
}
