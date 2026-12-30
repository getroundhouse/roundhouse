//! Only the chat can say whether the old agent was still idle when the switch reached it.

use protocol::event::{AgentTask, TaskKind};
use protocol::model::{RunId, StoppedBy};
use protocol::worker::executions::{EndRunOutcome, Execution, Input, Intent, WorkerEvent};

use super::super::{ChatStatus, Timing, Waiting};
use super::bench::{Bench, another_agent, idle, on, pending, queued, running};

async fn changing(timing: Timing) -> Bench {
    let mut bench = Bench::running_a().await;
    bench.ends_its_turn(1);
    bench.settled().await;
    bench.submit_elsewhere("b", timing).await;
    bench.prepared("b").await;
    bench.told_to_end_if_idle(1).await;
    bench
}

fn result(outcome: EndRunOutcome) -> WorkerEvent {
    WorkerEvent::EndRunCompleted { run: RunId::new(1), outcome }
}

#[tokio::test]
async fn a_turn_that_started_on_the_way_and_the_command_it_left_running_both_keep_the_switch_waiting() {
    let mut bench = changing(Timing::Later).await;
    bench.runs(super::bench::running_turn(2));
    bench.report(result(EndRunOutcome::Busy));
    bench.settled().await;
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::AnotherAgent));
    let tasks = vec![AgentTask::new("server", TaskKind::Command)];
    bench.runs(Execution { tasks, ..idle() });
    bench.settled().await;
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::AnotherAgent));
    assert_eq!(bench.saved_queue(), [queued("b")]);
    bench.runs(idle());
    bench.end_idle(1).await;
    bench.start_of("b").await;
}

#[tokio::test]
async fn the_switch_survives_a_hub_restart_before_or_after_the_worker_finishes_ending_the_run() {
    for before in [true, false] {
        let bench = changing(Timing::Now).await;
        let mut bench = bench.restart_the_hub().await;
        if before {
            bench.connect().await;
            bench.caught_up().await;
            bench.prepared("b").await;
            bench.settled().await;
            assert_eq!(bench.controls().delivery.waiting, Some(Waiting::AgentEnding));
        }
        bench.agent_goes(1);
        if before {
            bench.settled().await;
            assert_eq!(bench.saved_queue(), [pending("b")]);
            assert_eq!(bench.controls().delivery.waiting, Some(Waiting::AgentEnding));
        }
        bench.report(result(EndRunOutcome::Gone));
        if !before {
            bench.connect().await;
            bench.caught_up().await;
            bench.prepared("b").await;
        }
        let sent = bench.next_is("b", Intent::Immediate).await;
        bench.runs(on(sent.opening.run.get(), &another_agent(), running()));
        bench.accepts_on(sent.opening.run.get(), "b");
        bench.settled().await;
        assert_eq!(bench.log().last().unwrap(), "b taken");
    }
}

#[tokio::test]
async fn a_switch_whose_exit_cant_be_confirmed_leaves_a_warning_and_waits_for_the_real_exit() {
    let mut bench = changing(Timing::Now).await;
    bench.runs(Execution { input: Input::Unavailable, ..idle() });
    bench.report(result(EndRunOutcome::Failed("exit timed out".into())));
    bench.settled().await;
    assert_eq!(bench.controls().delivery.waiting, Some(Waiting::AnotherAgent));
    assert_eq!(bench.saved_queue(), [pending("b")]);
    assert!(bench.log().last().unwrap().contains("exit timed out"));
    bench.agent_goes(1);
    bench.start_of("b").await;
}

#[tokio::test]
async fn a_switch_doesnt_answer_a_stop_that_arrived_while_the_run_was_ending() {
    let mut bench = changing(Timing::Now).await;
    bench.queue("c").await;
    bench.chat.stop(StoppedBy::Person).await.unwrap();
    bench.agent_goes(1);
    bench.report(result(EndRunOutcome::Gone));
    bench.told_to_stop().await;
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    assert_eq!(bench.controls().activity.status, ChatStatus::Stopped);
    assert_eq!(bench.saved_queue(), [queued("c")]);
    assert_eq!(bench.log().last().unwrap(), "agent exited: Requested");
    bench.send_to_worker("d").await;
}
