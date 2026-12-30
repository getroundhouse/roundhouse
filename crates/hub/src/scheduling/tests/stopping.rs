use protocol::event::TurnOutcome;
use protocol::model::StoppedBy;
use protocol::worker::executions::{Execution, WorkerEvent};

use super::super::{Attempt, ChatStatus, Refusal, ScheduleControl, SubmitError, Timing, Waiting};
use super::bench::{Bench, busy, idle, pending, queued, running, starting, submission, withdrawn};

#[tokio::test]
async fn stop_between_attempts_withdraws_the_blocked_prompt_and_keeps_the_queue() {
    let mut bench = Bench::running_a().await;
    bench.submit_elsewhere("c", Timing::Later).await;
    bench.send_to_worker("b").await;
    bench.runs(busy());
    bench.blocks("b");
    bench.settled().await;
    assert_eq!(bench.saved_queue(), [queued("c"), pending("b")]);

    bench.chat.stop(StoppedBy::Person).await.unwrap();
    assert_eq!(bench.saved().control, ScheduleControl::Stopping { failed: None, by: StoppedBy::Person });
    assert_eq!(bench.saved_queue(), [queued("c")]);
    assert_eq!(bench.disposition("b"), withdrawn(Attempt::NotDelivered));
    bench.told_to_stop().await;

    // The agent being ready again is what b waited for.
    bench.runs(running());
    bench.settled().await;
    let view = bench.controls();
    assert_eq!(
        (view.activity.status, view.delivery.waiting),
        (ChatStatus::Stopping(false), Some(Waiting::StopOutcome))
    );

    bench.turn_ends(TurnOutcome::Cancelled);
    bench.runs(idle());
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    assert_eq!(bench.controls().activity.status, ChatStatus::Stopped);
    assert_eq!(bench.still_queued(), ["c".into()]);
    assert_eq!(bench.log(), ["a sent", "a taken", "b sent", "b dropped", "turn ended: Cancelled"]);

    bench.send("d").await;
    assert_eq!(bench.delivery().await.id.as_str(), "d", "neither b nor c went");
    bench.runs(super::bench::running_turn(2));
    bench.accepts("d");
    bench.ends_its_turn(2);
    bench.settled().await;
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::Login));
    bench.prepared("c").await;
    bench.end_idle(1).await;
    bench.start_of("c").await;
}

#[tokio::test]
async fn while_stopping_a_send_is_refused_and_a_prompt_can_still_be_queued() {
    let mut bench = Bench::running_a().await;
    bench.queue("c").await;
    bench.chat.stop(StoppedBy::Person).await.unwrap();
    let sent = bench.chat.submit(submission("b", Timing::Now)).await;
    assert!(matches!(sent, Err(SubmitError::Refused(Refusal::Stopping))));
    assert!(matches!(bench.chat.send_now("c".into()).await, Err(SubmitError::Refused(Refusal::Stopping))));
    bench.queue("e").await;
    assert_eq!(bench.saved_queue(), [queued("c"), queued("e")]);
    assert_eq!(bench.log(), ["a sent", "a taken"]);

    bench.told_to_stop().await;
    bench.runs(idle());
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    bench.send("b").await;
    assert_eq!(bench.delivery().await.id.as_str(), "b", "the refused ID is free");
}

#[tokio::test]
async fn stop_waits_behind_a_delivery_and_finishes_without_either_reply() {
    let mut bench = Bench::new().await;
    bench.send("a").await;
    let held = bench.commanded().await;
    bench.runs(starting());
    bench.settled().await;
    bench.chat.stop(StoppedBy::Person).await.unwrap();
    bench.settled().await;
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::StopOutcome), "the hub has sent it");
    bench.runs(running());
    bench.accepts("a");
    bench.runs(idle());
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    assert_eq!(bench.saved().control, ScheduleControl::Stopped);
    assert_eq!(bench.disposition("a"), withdrawn(Attempt::Accepted));
    drop(held);
    bench.told_to_stop().await;
    bench.settled().await;
    assert_eq!(bench.log(), ["a sent", "a unconfirmed", "a taken"]);
}

#[tokio::test]
async fn a_prompt_sent_and_stopped_before_the_hub_ever_reached_the_worker_never_goes() {
    let mut bench = Bench::offline().await;
    bench.send("a").await;
    bench.settled_offline().await;
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::Connection));
    bench.chat.stop(StoppedBy::Person).await.unwrap();
    assert_eq!(bench.saved().control, ScheduleControl::Stopped);

    bench.worker.restart();
    bench.connect().await;
    bench.send("b").await;
    bench.until("the watch to open", |view| view.delivery.waiting == Some(Waiting::Replay)).await;
    bench.runs(Execution::without_an_agent());
    assert_eq!(bench.delivery().await.id.as_str(), "b");
}

#[tokio::test]
async fn only_the_worker_can_finish_stopping_an_idle_agent_with_or_without_background_work() {
    for background in [true, false] {
        let mut bench = Bench::running_a().await;
        bench.turn_ends(TurnOutcome::Success);
        let mut execution = idle();
        if background {
            execution.tasks.push(protocol::event::AgentTask::new("server", protocol::event::TaskKind::Command));
        }
        bench.runs(execution.clone());
        bench.settled().await;
        assert_eq!(bench.controls().activity.has_tasks, background);
        assert_eq!(bench.background().tasks, execution.tasks);
        bench.request_stop().await;
        bench.exits(false);
        bench.runs(Execution::without_an_agent());
        bench.settled().await;
        assert_eq!(bench.saved().control, ScheduleControl::Stopping { failed: None, by: StoppedBy::Person });
        bench.report(WorkerEvent::Stopped);
        bench.settled().await;
        assert_eq!(bench.saved().control, ScheduleControl::Stopped);
        assert!(!bench.controls().activity.has_tasks);
        assert!(bench.background().tasks.is_empty());
    }
}

#[tokio::test]
async fn only_someone_pressing_stop_again_tries_again_after_it_fails() {
    let mut bench = Bench::running_a().await;
    bench.request_stop().await;
    bench.chat.stop(StoppedBy::Person).await.unwrap();
    bench.report(WorkerEvent::StopFailed { cause: "a server is still running".into() });
    bench.settled().await;
    let view = bench.controls();
    let failed = Some("a server is still running".to_owned());
    assert_eq!(bench.saved().control, ScheduleControl::Stopping { failed, by: StoppedBy::Person });
    assert_eq!((view.activity.status, view.delivery.waiting), (ChatStatus::Stopping(true), Some(Waiting::StopAgain)));

    // An earlier attempt's failure, reported late, and a new connection.
    bench.report(WorkerEvent::StopFailed { cause: "a server is still running".into() });
    bench.settled().await;
    bench.disconnect().await;
    bench.connect().await;
    bench.caught_up().await;
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::StopAgain));

    bench.chat.stop(StoppedBy::Person).await.unwrap();
    let again = bench.commanded().await;
    bench.settled().await;
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::StopOutcome));
    drop(again);
    bench.runs(idle());
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    bench.send("b").await;
    assert_eq!(bench.delivery().await.id.as_str(), "b", "the worker was told to stop twice in all");
}
