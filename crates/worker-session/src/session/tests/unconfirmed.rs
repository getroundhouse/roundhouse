#![cfg(test)]
//! A prompt that was sent to an agent which never says whether it took it.

use std::time::Duration;

use agents::{Activity, AgentOutput, ExecutionReport, HandoffOutcome};
use protocol::event::{AgentTask, EventBody, TaskKind};
use protocol::model::RunId;
use protocol::worker::sessions::{PromptFailure, RunExit, StopRequest, WorkerEvent};
use tokio::sync::mpsc;
use waiting::Gate;

use super::cancelling::{SlowChat, notified, runs_out};
use crate::session::{Fact, NotAdmitted};

const ENDED: [&str; 3] = ["run 1 exited as asked", "b unconfirmed", "idle, ready"];

/// Its agent has been sent `b`.
async fn sent() -> SlowChat {
    let mut slow = SlowChat::idle(Ok(())).await;
    send_b(&mut slow).await;
    slow
}

async fn send_b(slow: &mut SlowChat) {
    slow.chat.deliver("b", 2);
    waiting::task::for_signal("the agent to be sent it", slow.offered.notified()).await;
    slow.has_said_nothing().await;
}

fn makes_of_b(outcome: HandoffOutcome) -> AgentOutput {
    AgentOutput::Execution(ExecutionReport::Handoff { prompt: "b".into(), outcome })
}

fn accepted() -> AgentOutput {
    makes_of_b(HandoffOutcome::Accepted { turn: Some("one".into()) })
}

/// Its adapter has stopped waiting for an answer to `b`.
async fn unanswered() -> SlowChat {
    let mut slow = sent().await;
    let unknown = HandoffOutcome::Unknown { why: "the agent didn't answer".into() };
    slow.output.send(makes_of_b(unknown)).await.unwrap();
    assert_eq!(slow.chat.until("b unsettled").await, ["b unsettled"]);
    slow
}

/// Checks that `b` has no result, and that nothing else can be given to the agent before it has one.
fn is_outstanding(slow: &SlowChat) {
    let mut outstanding = None;
    let cursor = rrpc::Cursor { source: rrpc::SourceId { source: [0; 16], generation: [0; 16] }, through: 0 };
    let observed = slow.chat.session.lane().observe(|observed| {
        outstanding = Some(observed);
        Ok(cursor)
    });
    observed.unwrap();
    let Some(WorkerEvent::Outstanding { prompt, .. }) = outstanding else { panic!("missing observation") };
    assert_eq!(prompt, Some("b".into()));
    assert_eq!(slow.chat.hub.deliver(slow.chat.delivery("c", 3)), Err(NotAdmitted::Busy));
}

/// Move well past the adapter's reply timeout and let the session process another message.
async fn still_waiting(slow: &mut SlowChat) {
    tokio::time::advance(Duration::from_hours(1)).await;
    slow.has_said_nothing().await;
    assert!(!notified(&slow.told_to_exit));
    assert!(!notified(&slow.asked_to_cancel));
    is_outstanding(slow);
}

#[tokio::test(start_paused = true)]
async fn a_late_answer_settles_the_prompt_without_interrupting_the_agent() {
    let mut slow = unanswered().await;
    assert_eq!(slow.chat.hub.request_stop(StopRequest::IfIdle(RunId::new(1))), Err(NotAdmitted::Busy));
    still_waiting(&mut slow).await;
    slow.output.send(accepted()).await.unwrap();
    assert_eq!(slow.chat.until("b accepted in one").await, ["b accepted in one"]);
    slow.chat.deliver("c", 3);
    waiting::task::for_signal("the same agent to get c", slow.offered.notified()).await;
    assert!(!notified(&slow.told_to_exit));
}

#[tokio::test(start_paused = true)]
async fn a_request_to_end_the_wrong_run_leaves_an_unanswered_prompt_and_room_to_end_the_right_one() {
    let mut slow = unanswered().await;
    slow.chat.hub.request_stop(StopRequest::End(RunId::new(2))).unwrap();
    assert_eq!(slow.chat.until("run 2 Gone").await, ["run 2 Gone"]);
    still_waiting(&mut slow).await;
    slow.chat.hub.request_stop(StopRequest::End(RunId::new(1))).unwrap();
    slow.is_told_to_exit().await;
    slow.chat.until("terminating, run 1").await;
    slow.exit(true).await;
    assert_eq!(slow.chat.until("run 1 Gone").await, [&ENDED[..], &["run 1 Gone"]].concat());
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_prompt_leaves_a_turn_an_approval_and_background_work_alone() {
    let mut slow = unanswered().await;
    for (activity, shown) in [
        (Activity::Running(None), "running ?, ready, run 1"),
        (Activity::WaitingApproval(None), "asking in ?, ready, run 1"),
        (Activity::Idle, "idle, ready, run 1"),
    ] {
        slow.is_doing(activity).await;
        slow.chat.until(shown).await;
        still_waiting(&mut slow).await;
    }
    let tasks = vec![AgentTask::new("server", TaskKind::Command)];
    let body = EventBody::AgentTasks { tasks, stopped: Vec::new() };
    slow.output.send(AgentOutput::event(body, None)).await.unwrap();
    slow.chat.until("idle, ready, run 1, 1 in the background").await;
    still_waiting(&mut slow).await;
}

#[tokio::test(start_paused = true)]
async fn only_the_exit_ends_an_unanswered_attempt_and_keeps_the_agents_reason() {
    let mut slow = unanswered().await;
    still_waiting(&mut slow).await;
    let stderr_tail = vec!["killed".to_owned()];
    let exited =
        AgentOutput::Exited { code: None, signal: Some(9), stderr_tail: stderr_tail.clone(), requested: false };
    slow.output.send(exited).await.unwrap();

    let exit = slow.chat.next().await;
    let Fact::Event(WorkerEvent::RunExited {
        run,
        requested: false,
        during_a_turn: false,
        exit: RunExit { code: None, signal: Some(9), stderr_tail: tail, stopped_work: false },
    }) = exit
    else {
        panic!("{exit:?}")
    };
    assert_eq!((run, tail), (RunId::new(1), stderr_tail));
    let failed = slow.chat.next().await;
    let Fact::Event(WorkerEvent::PromptFailed { prompt, failure: PromptFailure::Unconfirmed(cause) }) = failed else {
        panic!("{failed:?}")
    };
    assert_eq!((prompt.as_str(), &*cause), ("b", "the agent exited without saying whether it took the prompt"));
    assert_eq!(slow.chat.until("idle, ready").await, ["idle, ready"]);
}

#[tokio::test(start_paused = true)]
async fn a_stop_hears_a_late_answer_or_reports_uncertainty_after_exit() {
    for answered in [true, false] {
        let mut slow = unanswered().await;
        slow.chat.hub.stop().unwrap();
        slow.is_told_to_exit().await;
        assert_eq!(slow.chat.until("terminating, run 1").await, ["terminating, run 1"]);
        is_outstanding(&slow);
        if answered {
            slow.output.send(accepted()).await.unwrap();
        }
        slow.exit(true).await;
        let read = slow.chat.until("stopped").await;
        if answered {
            assert_eq!(read, ["b accepted in one", "run 1 exited as asked", "idle, ready", "stopped"]);
        } else {
            assert_eq!(read, [&ENDED[..], &["stopped"]].concat());
        }
    }
}

#[tokio::test(start_paused = true)]
async fn stop_ends_the_run_mid_turn_when_the_agent_never_answers_a_steer() {
    let mut slow = SlowChat::idle(Ok(())).await;
    slow.is_doing(Activity::Running(None)).await;
    slow.chat.until("running ?, ready, run 1").await;
    send_b(&mut slow).await;

    slow.chat.hub.stop().unwrap();
    slow.call_runs_out().await;
    assert_eq!(slow.chat.until("terminating, run 1").await, ["b unsettled", "terminating, run 1"]);
    is_outstanding(&slow);
    slow.exit(true).await;

    assert_eq!(
        slow.chat.until("stopped").await,
        ["run 1 exited as asked mid-turn", "b unconfirmed", "idle, ready", "stopped"]
    );
    assert!(!notified(&slow.asked_to_cancel));
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_an_agent_whose_handoff_never_returns_and_still_hears_a_late_answer() {
    for answers in ["before the limit", "before the exit", "never"] {
        let mut slow = SlowChat::idle_with_answer(Ok(()), Gate::closed()).await;
        slow.chat.deliver("b", 2);
        waiting::task::for_signal("the agent to be sent it", slow.offered.notified()).await;
        slow.chat.hub.stop().unwrap();
        tokio::task::yield_now().await;
        if answers == "before the limit" {
            slow.output.send(accepted()).await.unwrap();
            assert_eq!(slow.chat.until("b accepted in one").await, ["b accepted in one"]);
        }
        slow.call_runs_out().await;
        if answers == "before the exit" {
            is_outstanding(&slow);
            slow.output.send(accepted()).await.unwrap();
        }
        slow.exit(true).await;

        let read = slow.chat.until("stopped").await;
        let expected = match answers {
            "before the limit" => vec!["terminating, run 1", "run 1 exited as asked", "idle, ready"],
            "before the exit" => {
                vec!["b unsettled", "terminating, run 1", "b accepted in one", "run 1 exited as asked", "idle, ready"]
            }
            _ => [&["b unsettled", "terminating, run 1"][..], &ENDED].concat(),
        };
        assert_eq!(read, [&expected[..], &["stopped"]].concat(), "answered {answers}");
        assert!(!notified(&slow.asked_to_cancel), "a stuck agent was asked to cancel");
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_stop_keeps_the_prompt_until_the_agent_exits() {
    let mut slow = unanswered().await;
    slow.chat.hub.stop().unwrap();
    slow.is_told_to_exit().await;
    runs_out().await;
    assert_eq!(slow.chat.until("stop failed").await, ["terminating, run 1", "idle, run 1", "stop failed"]);
    still_waiting(&mut slow).await;
    slow.exit(true).await;
    assert_eq!(slow.chat.until("idle, ready").await, ENDED);
}

#[tokio::test]
async fn losing_output_while_idle_blocks_new_prompts_until_stop_confirms_exit() {
    let mut slow = SlowChat::idle(Ok(())).await;
    drop(slow.output);
    slow.chat.until("idle, run 1").await;
    slow.chat.deliver("b", 2);
    assert_eq!(slow.chat.until("b blocked").await, ["b blocked"]);
    assert!(!notified(&slow.offered));
    slow.chat.hub.stop().unwrap();
    waiting::task::for_signal("the agent to be told to exit", slow.told_to_exit.notified()).await;
    slow.exits.open();
    assert_eq!(
        slow.chat.until("stopped").await,
        ["terminating, run 1", "run 1 exited as asked", "idle, ready", "stopped"]
    );
    slow.chat.deliver("c", 3);
    slow.chat.until("starting, run 3").await;
}

#[tokio::test(start_paused = true)]
async fn lost_output_keeps_the_prompt_outstanding_until_stop_confirms_exit() {
    for already_unanswered in [false, true] {
        let mut slow = if already_unanswered { unanswered().await } else { sent().await };
        slow.output = mpsc::channel(1).0;
        let read = slow.chat.until("idle, run 1").await;
        assert_eq!(read.contains(&"b unsettled".to_owned()), !already_unanswered);
        tokio::time::advance(Duration::from_hours(1)).await;
        assert!(!notified(&slow.told_to_exit));
        is_outstanding(&slow);
        slow.chat.hub.stop().unwrap();
        slow.is_told_to_exit().await;
        assert_eq!(slow.chat.until("terminating, run 1").await, ["terminating, run 1"]);
        is_outstanding(&slow);
        slow.exits.open();
        assert_eq!(slow.chat.until("stopped").await, [&ENDED[..], &["stopped"]].concat());
    }
}

#[tokio::test(start_paused = true)]
async fn an_admitted_stop_waits_for_the_answer_or_the_adapter_to_give_up() {
    for answered in [true, false] {
        let mut slow = sent().await;
        slow.chat.hub.stop().unwrap();
        slow.has_said_nothing().await;
        assert!(slow.chat.session.lane().ending(None));
        assert!(!notified(&slow.told_to_exit) && !notified(&slow.asked_to_cancel));

        if answered {
            slow.cancels.open();
            slow.output.send(accepted()).await.unwrap();
            assert_eq!(
                slow.chat.until("stopped").await,
                ["b accepted in one", "terminating, run 1", "idle, ready, run 1", "stopped"]
            );
            assert!(notified(&slow.asked_to_cancel));
            assert!(!notified(&slow.told_to_exit));
        } else {
            let unknown = HandoffOutcome::Unknown { why: "no reply".into() };
            slow.output.send(makes_of_b(unknown)).await.unwrap();
            slow.is_told_to_exit().await;
            slow.exit(true).await;
            let read = slow.chat.until("stopped").await;
            assert_eq!(read, [&["b unsettled", "terminating, run 1"][..], &ENDED, &["stopped"]].concat());
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_prompt_answer_and_cancel_share_five_seconds_then_exit_gets_five_more() {
    for answered in [false, true] {
        let mut slow = sent().await;
        let started = tokio::time::Instant::now();
        slow.chat.hub.stop().unwrap();
        tokio::time::advance(Duration::from_secs(4)).await;
        slow.has_said_nothing().await;
        assert!(!notified(&slow.told_to_exit));
        if answered {
            slow.output.send(accepted()).await.unwrap();
            slow.chat.until("b accepted in one").await;
            waiting::task::for_signal("the interrupt", slow.asked_to_cancel.notified()).await;
        }
        slow.chat.hub.stop().unwrap();
        tokio::time::advance(Duration::from_secs(1)).await;
        slow.is_told_to_exit().await;
        assert_eq!(started.elapsed(), Duration::from_secs(5));
        slow.chat.until("terminating, run 1").await;
        if !answered {
            is_outstanding(&slow);
            slow.output.send(accepted()).await.unwrap();
            slow.chat.until("b accepted in one").await;
        }
        slow.nearly_runs_out(Duration::from_secs(5)).await;
        tokio::time::advance(super::cancelling::LAST).await;
        slow.chat.until("idle, run 1").await;
        let Fact::Event(WorkerEvent::StopFailed { cause }) = slow.chat.next().await else { panic!("expected failure") };
        assert_eq!(cause, "couldn't confirm that the agent exited within 5 s");
        assert_eq!(started.elapsed(), Duration::from_secs(10));
        slow.exit(true).await;
        slow.chat.until("idle, ready").await;
    }
}
