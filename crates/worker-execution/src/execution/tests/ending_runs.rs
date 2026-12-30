#![cfg(test)]
use agents::{Activity, AgentOutput};
use protocol::capability::Report;
use protocol::capability::turns::{Goal, GoalStatus};
use protocol::model::RunId;
use protocol::worker::executions::{EndRunOutcome, StopRequest, WorkerEvent};

use super::cancelling::{SlowChat, notified, runs_out};
use crate::execution::{Fact, NotAdmitted};

#[tokio::test(start_paused = true)]
async fn the_worker_checks_work_and_goals_again_before_ending_an_idle_run() {
    let mut slow = SlowChat::idle(Ok(())).await;
    let request = StopRequest::IfIdle(RunId::new(1));
    slow.begin().await;
    slow.chat.until("running 1, ready, run 1").await;
    slow.chat.hub.request_stop(request).unwrap();
    slow.chat.until("run 1 Busy").await;
    {
        slow.during(Activity::WaitingApproval).await;
        slow.chat.until("asking in 1, ready, run 1").await;
        slow.chat.hub.request_stop(request).unwrap();
        slow.chat.until("run 1 Busy").await;
    }
    slow.finish().await;
    slow.chat.until("idle, ready, run 1").await;
    let goal = Goal {
        status: GoalStatus::Blocked,
        objective: "Fix the build".into(),
        used_tokens: 0,
        created_at: None,
        reply: None,
        budget_tokens: None,
        used_seconds: None,
        turns: None,
        blocked_at: None,
    };
    slow.output.send(AgentOutput::Report(Report::Goal { goal: Some(goal) })).await.unwrap();
    slow.chat.hub.request_stop(request).unwrap();
    assert_eq!(slow.chat.until("run 1 Busy").await, ["run 1 Busy"]);
    assert!(!notified(&slow.asked_to_cancel) && !notified(&slow.told_to_exit));

    slow.output.send(AgentOutput::Report(Report::Goal { goal: None })).await.unwrap();
    slow.chat.hub.request_stop(request).unwrap();
    slow.is_told_to_exit().await;
    assert_eq!(slow.chat.hub.deliver(slow.chat.delivery("b", 2)), Err(NotAdmitted::Busy));
    slow.chat.until("terminating, run 1").await;
    slow.has_said_nothing().await;
    slow.exit(true).await;
    assert_eq!(slow.chat.until("run 1 Gone").await, ["run 1 exited as asked", "idle, ready", "run 1 Gone"]);
}

#[tokio::test(start_paused = true)]
async fn an_old_request_cant_end_the_current_run_and_a_forced_end_cant_keep_it_warm() {
    let mut slow = SlowChat::idle(Ok(())).await;
    for old in [StopRequest::IfIdle(RunId::new(0)), StopRequest::End(RunId::new(0))] {
        slow.chat.hub.request_stop(old).unwrap();
        assert_eq!(slow.chat.until("run 0 Gone").await, ["run 0 Gone"]);
    }
    slow.begin().await;
    slow.chat.hub.request_stop(StopRequest::End(RunId::new(1))).unwrap();
    slow.is_told_to_exit().await;
    assert!(!notified(&slow.asked_to_cancel));
    slow.exit(true).await;
    let read = slow.chat.until("run 1 Gone").await;
    assert_eq!(read[read.len() - 3..], ["run 1 exited as asked mid-turn", "idle, ready", "run 1 Gone"]);
}

#[tokio::test(start_paused = true)]
async fn a_timeout_is_neither_an_exit_nor_permission_to_try_again_by_itself() {
    let mut slow = SlowChat::idle(Ok(())).await;
    let request = StopRequest::IfIdle(RunId::new(1));
    slow.chat.hub.request_stop(request).unwrap();
    slow.is_told_to_exit().await;
    runs_out().await;
    assert_eq!(slow.chat.until("idle, run 1").await, ["terminating, run 1", "idle, run 1"]);
    assert!(matches!(
        slow.chat.next().await,
        Fact::Event(WorkerEvent::EndRunCompleted { outcome: EndRunOutcome::Failed(_), .. })
    ));
    slow.chat.hub.request_stop(request).unwrap();
    assert_eq!(slow.chat.until("run 1 Busy").await, ["run 1 Busy"]);
    slow.exit(true).await;
    assert_eq!(slow.chat.until("idle, ready").await, ["run 1 exited as asked", "idle, ready"]);
}
