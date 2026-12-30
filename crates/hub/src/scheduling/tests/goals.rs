//! An unfinished goal, which the agent goes back to by itself while it's active. The queue waits for it to be met or
//! cleared, and nothing else does.

use protocol::capability::turns::{Goal, GoalStatus};
use protocol::event::TurnOutcome;
use protocol::model::RunId;
use protocol::worker::executions::{Execution, Intent, WorkerEvent};

use super::super::{ChatStatus, Failure, Refusal, ScheduleControl, SubmitError, Timing, Waiting};
use super::bench::{Bench, idle, on, queued, run, running, running_turn, starting};

impl Bench {
    pub(super) fn goal_is(&self, run: u64, status: Option<GoalStatus>) {
        let goal = |status| Goal {
            reply: None,
            blocked_at: None,
            created_at: Some(1),
            objective: "Fix the build".into(),
            status,
            budget_tokens: None,
            used_tokens: 0,
            used_seconds: None,
            turns: None,
        };
        self.report(WorkerEvent::GoalChanged { run: RunId::new(run), goal: status.map(goal).map(Box::new) });
    }

    /// `a` left a goal at `status` in a turn that has ended, with `c` queued behind it all along.
    pub(super) async fn between_turns(status: GoalStatus) -> Self {
        let bench = Self::running_a().await;
        bench.queue("c").await;
        bench.goal_is(1, Some(status));
        bench.ends_its_turn(1);
        bench.settled().await;
        bench
    }

    async fn holds_both_for_the_goal(&self) {
        self.refuses_to_switch("b", "e").await;
        assert_eq!(self.controls().delivery.waiting, Some(Waiting::Goal));
        assert_eq!(self.saved_queue(), ["c", "e"].map(queued));
    }

    async fn holds_c_for_the_goal(&self) {
        self.settled().await;
        assert_eq!(self.controls().delivery.waiting, Some(Waiting::Goal));
        assert_eq!(self.saved_queue(), [queued("c")], "still there to edit");
    }
}

#[tokio::test]
async fn clearing_a_goal_doesnt_restart_a_stopped_or_failed_chat() {
    for stopping in [true, false] {
        let mut bench = Bench::between_turns(GoalStatus::Active).await;
        bench.submit_elsewhere("e", Timing::Later).await;
        bench.runs(running_turn(2));
        let control = if stopping {
            bench.request_stop().await;
            assert!(matches!(bench.sends_elsewhere("b").await, Err(SubmitError::Refused(Refusal::Stopping))));
            bench.turn_ends_on(1, 2, TurnOutcome::Cancelled);
            bench.runs(idle());
            bench.report(WorkerEvent::Stopped);
            ScheduleControl::Stopped
        } else {
            bench.turn_ends_on(1, 2, TurnOutcome::Error);
            bench.runs(idle());
            ScheduleControl::Failed { why: Failure::Turn { errors: vec!["usage limit".into()] } }
        };

        bench.refuses_to_switch("b", "e").await;
        assert_eq!(bench.saved().control, control);
        bench.goal_is(1, None);
        bench.settled().await;
        assert_eq!((bench.saved().control, bench.saved_queue()), (control, ["c", "e"].map(queued).into()));
    }
}

#[tokio::test]
async fn a_send_after_a_stop_lets_the_chat_go_on_but_not_the_queue_behind_a_paused_goal() {
    let mut bench = Bench::between_turns(GoalStatus::Active).await;
    bench.request_stop().await;
    bench.goal_is(1, Some(GoalStatus::Paused));
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    let mut bench = bench.restart_the_hub().await;
    bench.connect().await;
    assert_eq!(bench.caught_up().await.activity.status, ChatStatus::Stopped);
    assert_eq!(bench.saved().goal, Some(GoalStatus::Paused));

    bench.send("b").await;
    bench.next_is("b", Intent::Immediate).await;
    bench.runs(running_turn(2));
    bench.accepts("b");
    bench.ends_its_turn(2);

    bench.holds_c_for_the_goal().await;
    assert_eq!(bench.saved().control, ScheduleControl::Active);
    bench.goal_is(1, None);
    bench.next_is("c", Intent::SeparateTurn).await;
}

#[tokio::test]
async fn a_goal_still_holds_the_queue_and_refuses_a_switch_after_losing_the_agent_worker_and_hub() {
    let mut bench = Bench::between_turns(GoalStatus::Active).await;
    bench.submit_elsewhere("e", Timing::Later).await;
    bench.exits(false);
    bench.runs(Execution::without_an_agent());
    bench.goal_is(1, None);
    bench.holds_both_for_the_goal().await;
    bench.lose_the_worker().await;
    bench.caught_up().await;
    bench.holds_both_for_the_goal().await;
    let mut bench = bench.restart_the_hub().await;
    bench.holds_both_for_the_goal().await;
    bench.connect().await;
    bench.caught_up().await;
    bench.holds_both_for_the_goal().await;

    // Only the new run can report that the goal was cleared.
    bench.send("b").await;
    let next = bench.next_is("b", Intent::Immediate).await.opening.run.get();
    bench.runs(on(next, &run().selection, starting()));
    bench.goal_is(1, None);
    bench.settled().await;
    assert_eq!(bench.saved().goal, Some(GoalStatus::Active));
    bench.goal_is(next, None);
    bench.runs(on(next, &run().selection, running()));
    bench.accepts_on(next, "b");
    bench.settled().await;
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::TurnEnd));
    bench.turn_ends_on(next, 1, TurnOutcome::Success);
    bench.runs(on(next, &run().selection, idle()));
    bench.next_is("c", Intent::SeparateTurn).await;
}

#[tokio::test]
async fn a_goal_finished_while_the_hub_was_away_is_read_before_the_queue_moves() {
    let mut bench = Bench::between_turns(GoalStatus::Active).await;
    bench.disconnect().await;
    bench.goal_is(1, Some(GoalStatus::Met));
    bench.runs(running_turn(2));
    bench.goal_is(1, Some(GoalStatus::Active));
    bench.ends_its_turn(2);
    bench.connect().await;
    bench.caught_up().await;
    bench.holds_c_for_the_goal().await;

    bench.disconnect().await;
    bench.runs(running_turn(3));
    bench.goal_is(1, Some(GoalStatus::Met));
    bench.connect().await;
    assert_eq!(bench.caught_up().await.delivery.waiting, Some(Waiting::TurnEnd));
    bench.ends_its_turn(3);
    bench.next_is("c", Intent::SeparateTurn).await;
}
