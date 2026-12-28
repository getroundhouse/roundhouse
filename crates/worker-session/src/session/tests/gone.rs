#![cfg(test)]
//! A prompt turned away as if its agent had exited, with nothing yet to show that it did.

use agents::{Activity, NotHandedOff};

use super::cancelling::{LAST, SlowChat, notified, runs_out};
use crate::session::commands::EXIT_WAIT;

/// Its agent has turned `b` away, and nothing has come of that yet.
pub(super) async fn turned_away() -> SlowChat {
    let mut slow = SlowChat::idle(Err(NotHandedOff::Gone)).await;
    slow.chat.deliver("b", 2);
    waiting::task::for_signal("the agent to be offered it", slow.offered.notified()).await;
    slow.has_said_nothing().await;
    slow
}

/// Its agent turned `b` away and wasn't seen to exit in time.
async fn blocked() -> SlowChat {
    let mut slow = turned_away().await;
    slow.nearly_runs_out(EXIT_WAIT).await;
    tokio::time::advance(LAST).await;
    assert_eq!(slow.chat.until("b blocked").await, ["idle, run 1", "b blocked"], "it isn't shown as ready");
    slow
}

#[tokio::test(start_paused = true)]
async fn an_agent_seen_to_exit_in_time_is_replaced_for_the_prompt_it_turned_away() {
    let mut slow = turned_away().await;
    slow.nearly_runs_out(EXIT_WAIT).await;

    let script = serde_json::json!([{"on":"turn/start","actions":[super::harness::accepted("one")]}]);
    std::fs::write(slow.chat.room.path().join("native-script.json"), script.to_string()).unwrap();
    slow.exit(false).await;

    let read = slow.chat.until("starting, run 2 launching").await;
    assert_eq!(read, ["run 1 exited", "idle, ready", "starting, run 2 launching"]);
    tokio::time::resume();
    assert_eq!(
        slow.chat.until("b accepted in one").await,
        ["starting, run 2", "running one, ready, run 2", "b accepted in one"]
    );
}

#[tokio::test(start_paused = true)]
async fn an_agent_not_seen_to_exit_is_left_to_work_and_offered_nothing_more() {
    let mut slow = blocked().await;

    // As a goal can by itself.
    slow.is_doing(Activity::Running(None)).await;
    assert_eq!(slow.chat.until("running ?, run 1").await, ["running ?, run 1"]);
    slow.chat.deliver("c", 3);
    assert_eq!(slow.chat.until("c blocked").await, ["c blocked"]);
    slow.is_doing(Activity::Idle).await;
    assert_eq!(slow.chat.until("idle, run 1").await, ["idle, run 1"]);
    slow.chat.deliver("d", 4);
    assert_eq!(slow.chat.until("d blocked").await, ["d blocked"]);
    runs_out().await;

    slow.has_said_nothing().await;
    assert!(!notified(&slow.offered));
    assert!(!notified(&slow.told_to_exit));
}

#[tokio::test(start_paused = true)]
async fn an_agent_seen_to_exit_late_is_replaced_once_the_prompt_is_sent_again() {
    let mut slow = blocked().await;

    slow.exit(false).await;

    assert_eq!(slow.chat.until("idle, ready").await, ["run 1 exited", "idle, ready"]);
    slow.chat.deliver("b", 3);
    assert_eq!(slow.chat.until("starting, run 3 launching").await, ["starting, run 3 launching"]);
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_an_agent_that_turned_a_prompt_away_even_if_cancel_would_succeed() {
    for stopped_while_waiting in [true, false] {
        let mut slow = if stopped_while_waiting { turned_away().await } else { blocked().await };
        slow.cancels.open();

        slow.chat.hub.stop().unwrap();

        slow.is_told_to_exit().await;
        assert!(!notified(&slow.asked_to_cancel));
        let mut read = slow.chat.until("terminating, run 1").await;
        slow.has_said_nothing().await;
        slow.exit(true).await;
        read.extend(slow.chat.until("stopped").await);
        let settled: &[_] = if stopped_while_waiting { &["idle, run 1", "b blocked"] } else { &[] };
        let ended = ["terminating, run 1", "run 1 exited as asked", "idle, ready", "stopped"];
        assert_eq!(read, [settled, &ended].concat());
        slow.chat.deliver("c", 3);
        slow.chat.until("starting, run 3 launching").await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_stop_that_sees_no_exit_fails_and_leaves_the_run_and_its_block() {
    let mut slow = blocked().await;
    slow.chat.hub.stop().unwrap();
    slow.is_told_to_exit().await;

    runs_out().await;

    let read = slow.chat.until("stop failed").await;
    assert_eq!(read, ["terminating, run 1", "idle, run 1", "stop failed"]);
    slow.chat.deliver("c", 3);
    assert_eq!(slow.chat.until("c blocked").await, ["c blocked"]);
    assert!(!notified(&slow.offered));
}

#[tokio::test(start_paused = true)]
async fn closing_doesnt_wait_out_the_limit_of_a_prompt_turned_away() {
    let mut slow = turned_away().await;

    slow.chat.session.stop_admitting();

    slow.is_told_to_exit().await;
    slow.exit(true).await;
    let ended = waiting::task::for_signal("the session to end", slow.chat.session.ended()).await;
    assert_eq!(ended, Ok(()));
    let read = slow.chat.until("idle, ready").await;
    assert_eq!(read, ["idle, run 1", "b blocked", "terminating, run 1", "run 1 exited as asked", "idle, ready"]);
}

#[tokio::test(start_paused = true)]
async fn a_stop_already_waiting_when_a_refusal_gets_its_exit_prevents_a_second_launch() {
    use protocol::model::RunId;

    use super::harness::selection;
    use crate::session::Launch;

    for exit_first in [false, true] {
        let answer = waiting::Gate::closed();
        if !exit_first {
            answer.open();
        }
        let mut slow = SlowChat::idle_with_answer(Err(NotHandedOff::Gone), answer.clone()).await;
        let mut delivery = slow.chat.delivery("b", 2);
        delivery.launch.launch = Launch::new(RunId::new(2), selection(), |_, _| {
            Box::pin(async { Err(agents::AgentError::Refused("the replacement was launched".into())) })
        });
        slow.chat.hub.deliver(delivery).unwrap();
        waiting::task::for_signal("the refusal", slow.offered.notified()).await;
        slow.has_said_nothing().await;

        slow.chat.hub.stop().unwrap();
        slow.exit(false).await;
        if exit_first {
            // The channel has one slot. Wait for the session to read the exit before returning the refusal.
            drop(slow.output.reserve().await.unwrap());
            answer.open();
        }
        let read = slow.chat.until("stopped").await;

        assert!(read.iter().any(|line| line == "b blocked"), "{read:?}");
        assert!(!read.iter().any(|line| line.contains("run 2")), "{read:?}");
    }
}
