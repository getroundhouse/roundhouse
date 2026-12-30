//! Which settings the agent can apply while it works on a goal.

use protocol::capability::settings::Speed;
use protocol::capability::turns::GoalStatus;
use protocol::event::TurnOutcome;
use protocol::prompt::ModelSelection;
use protocol::worker::executions::Intent;

use super::super::{ChatStatus, PromptState, Timing, Waiting};
use super::bench::{Bench, idle, on, pending, promoted, queued, run, running_turn};

/// With a speed the bench's runs don't have.
fn faster() -> ModelSelection {
    ModelSelection { speed: Speed::Fast, ..run().selection }
}

#[tokio::test]
async fn send_now_bypasses_the_queue_but_a_change_of_speed_waits_for_the_goal_and_holds_later_input() {
    let mut bench = Bench::between_turns(GoalStatus::Active).await;
    bench.submit_with(faster(), "b", Timing::Later).await;
    bench.chat.send_now("b".into()).await.unwrap();
    bench.send("d").await;
    bench.settled().await;
    let view = bench.controls();
    assert_eq!((view.delivery.waiting, view.activity.status), (Some(Waiting::GoalTurns), ChatStatus::Preparing));

    assert_eq!(bench.saved_queue(), [queued("c"), pending("b"), pending("d")]);
    bench.goal_is(1, Some(GoalStatus::Paused));
    let sent = bench.next_is("b", Intent::Immediate).await;
    assert_eq!(sent.prompt.selection.as_deref(), Some(&faster()));
    bench.runs(on(1, &faster(), running_turn(2)));
    bench.accepts("b");
    bench.settled().await;
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::TurnEnd), "d is to run as it was sent");
    bench.turn_ends_on(1, 2, TurnOutcome::Success);
    bench.runs(on(1, &faster(), idle()));
    bench.next_is("d", Intent::Immediate).await;
}

/// The hub's own check can pass just before the goal it hasn't heard of starts. A prompt let go from the queue has left
/// it by then, so this holds it too.
#[tokio::test]
async fn a_prompt_the_agent_blocked_for_its_goal_goes_again_only_once_the_goal_lets_it() {
    for (timing, intent, held) in
        [(Timing::Now, Intent::Immediate, pending("b")), (Timing::Later, Intent::SeparateTurn, promoted("b"))]
    {
        let mut bench = Bench::running_a().await;
        bench.ends_its_turn(1);
        bench.submit_with(faster(), "b", timing).await;
        bench.next_is("b", intent).await;
        bench.goal_is(1, Some(GoalStatus::Active));
        bench.blocks("b");
        bench.settled().await;
        assert_eq!((bench.controls().delivery.waiting, bench.saved_queue()), (Some(Waiting::GoalTurns), vec![held]));

        // More of the same news isn't a reason to try again.
        bench.goal_is(1, Some(GoalStatus::Active));
        bench.runs(idle());
        bench.settled().await;
        assert_eq!(bench.sent(), [("b".into(), PromptState::Pending)]);
        bench.goal_is(1, Some(GoalStatus::Paused));
        bench.next_is("b", intent).await;
    }
}
