#![cfg(test)]
//! A Cancel of a Codex whose goal is active, up to an exit that the test holds.
use super::handoff::partly_taken::open;
use super::handoff::script::heard;
use super::script::turn;
use super::stalled_cancel::{cancel, checkpoint, goal_is};
use crate::AgentError;
use crate::jsonrpc::REPLY_WAIT;

#[tokio::test(start_paused = true)]
async fn a_goals_next_turn_is_interrupted_only_if_announced_before_the_pause_reply() {
    for early in [true, false] {
        let (mut codex, mut said) = open(true).await;
        for says in [turn("thread", "one", "inProgress"), goal_is("active"), turn("thread", "one", "completed")] {
            codex.say(says).await;
        }
        heard(&mut said, "idle, ready").await;
        let cancelling = cancel(&codex).await;
        let next = turn("thread", "two", "inProgress");
        if early {
            codex.say(next).await;
            heard(&mut said, "begin working, ready").await;
            assert_eq!(codex.take().await, "thread/goal/set");
            assert_eq!(codex.take().await, "turn/interrupt");
            codex.say(turn("thread", "two", "interrupted")).await;
            let ended = heard(&mut said, "idle, ready").await;
            assert!(ended.contains(&"turn ended: Cancelled".to_owned()));
            waiting::task::for_signal("the process to be ended", codex.shared.run.stop_asked()).await;
        } else {
            assert_eq!(codex.take().await, "thread/goal/set");
            waiting::task::for_signal("the process to be ended", codex.shared.run.stop_asked()).await;
            codex.say(next).await;
            heard(&mut said, "begin working, ready").await;
        }
        tokio::time::advance(REPLY_WAIT).await;
        assert!(!cancelling.is_finished(), "it hasn't exited");

        codex.shared.run.exit(None, Some(15), Vec::new(), true).await;
        let cancelled = waiting::task::for_signal("the cancel to be over", cancelling).await.unwrap();
        assert!(matches!(cancelled, Err(AgentError::Exited)), "{cancelled:?}");
        assert_eq!(heard(&mut said, "exited").await, ["exited"]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_goal_active_for_only_part_of_a_cancel_ends_codex_and_one_that_was_over_before_it_doesnt() {
    let (mut codex, mut said) = open(true).await;
    for says in [turn("thread", "one", "inProgress"), goal_is("active"), goal_is("blocked"), checkpoint()] {
        codex.say(says).await;
    }
    heard(&mut said, "test/said").await;
    let cancelling = cancel(&codex).await;
    assert_eq!(codex.take().await, "turn/interrupt");
    codex.say(turn("thread", "one", "interrupted")).await;
    waiting::task::for_signal("the cancel to be over", cancelling).await.unwrap().unwrap();

    let (mut codex, mut said) = open(true).await;
    codex.say(turn("thread", "one", "inProgress")).await;
    let cancelling = cancel(&codex).await;
    assert_eq!(codex.take().await, "turn/interrupt");
    for says in [goal_is("active"), goal_is("blocked"), turn("thread", "one", "interrupted")] {
        codex.say(says).await;
    }
    heard(&mut said, "turn ended: Cancelled").await;
    waiting::task::for_signal("the process to be ended", codex.shared.run.stop_asked()).await;
    codex.shared.run.exit(None, Some(15), Vec::new(), true).await;
    let cancelled = waiting::task::for_signal("the cancel to be over", cancelling).await.unwrap();
    assert!(matches!(cancelled, Err(AgentError::Exited)), "{cancelled:?}");
}
