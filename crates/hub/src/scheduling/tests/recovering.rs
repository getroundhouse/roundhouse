use std::sync::Weak;

use protocol::client::chat_controls::Suspension;
use protocol::event::{AgentTask, EventBody, NoticeLevel, TaskKind, TurnOutcome};
use protocol::model::{RunId, Seq, StoppedBy};
use protocol::worker::executions::{Execution, Intent, RunExit, WorkerEvent};
use protocol::worker::v8::RPC_TIMEOUT;
use rrpc::{Error, ProcessingError};

use super::super::{ChatStatus, Disposition, Failure, Lost, PromptState, ScheduleControl, Waiting};
use super::bench::{Bench, idle, on, pending, queued, run, running};
use super::reconciling::Back;

#[tokio::test]
async fn a_queued_prompt_stays_editable_until_the_hub_has_caught_up() {
    use super::super::dispatch::Dispatch;
    use super::super::link::{self, Link};
    use super::bench::{claude, codex};
    use crate::worker_link::WorkerLinkId;

    let mut bench = Bench::running_a().await;
    bench.ends_its_turn(1);
    bench.settled().await;
    bench.disconnect().await;
    bench.queue("c").await;
    bench.report(WorkerEvent::Outstanding { prompt: None, stop: false, control: None });
    bench.runs(super::bench::running_turn(2));

    // Decide after the old connection's report, before reading the new turn that follows it.
    let (mut dispatch, _) = Dispatch::open(bench.store.clone(), "s".into(), [claude(), codex()].into()).unwrap();
    let connection = bench.worker.connect();
    let client = connection.client();
    let (send, mut records) = tokio::sync::mpsc::channel(1);
    let watch = link::open("s".into(), dispatch.cursor(), client.clone(), send, Weak::new()).await.unwrap();
    let link = Link { id: WorkerLinkId::next(), client, watch: Some(watch) };
    let record = waiting::task::for_signal("the old report", records.recv()).await.unwrap();
    assert_eq!(dispatch.record(&record.event, None).unwrap(), crate::store::Report::Recorded);
    let decision = dispatch.decide(Some(&link)).unwrap();
    assert!(decision.sent.is_none());
    assert_eq!(dispatch.facts_on(Some(&link)).unwrap().next(), hub_scheduling::Next::Wait(Waiting::Replay));

    // Lose the connection before acknowledging the record. The next hub resumes after it.
    drop((record, link, connection, dispatch));
    let mut bench = bench.restart_the_hub().await;
    bench.connect().await;
    assert_eq!(bench.caught_up().await.delivery.waiting, Some(Waiting::TurnEnd));
    assert_eq!(bench.saved_queue(), [queued("c")]);
    bench.ends_its_turn(2);
    bench.next_is("c", Intent::SeparateTurn).await;
}

#[tokio::test]
async fn a_reply_that_times_out_after_the_outcome_costs_the_connection_and_nothing_else() {
    let mut bench = Bench::new().await;
    bench.send("a").await;
    let held = bench.commanded().await;
    bench.runs(running());
    bench.accepts("a");
    bench.settled().await;
    tokio::time::pause();
    tokio::time::advance(RPC_TIMEOUT).await;
    tokio::time::resume();
    bench.settled().await;
    assert_eq!((bench.disposition("a"), bench.saved().control), (Disposition::Delivered, ScheduleControl::Active));

    // The connection takes no more commands for the chat until it's replaced.
    bench.send("b").await;
    assert_eq!(bench.lost().await, Lost::Command(Error::Disconnected));
    assert_eq!(bench.saved_queue(), [pending("b")]);
    drop(held);
    bench.settled_offline().await;
    let view = bench.controls();
    assert_eq!(
        (view.activity.status, view.delivery.waiting, view.activity.stale),
        (ChatStatus::Working, Some(Waiting::Connection), true)
    );
    assert_eq!(bench.sent(), [("b".into(), PromptState::Pending)], "the connection refused b");
    bench.connect().await;
    assert_eq!(bench.delivery().await.id.as_str(), "b");
    bench.accepts("b");
    bench.settled().await;
    assert_eq!(bench.log(), ["a sent", "a taken", "b sent", "b taken"]);
}

#[tokio::test]
async fn a_hub_that_restarts_goes_on_from_its_database() {
    let mut bench = Bench::running_a().await;
    bench.queue("c").await;
    bench.send("b").await;
    let before = bench.delivery().await;
    assert_eq!(before.id.as_str(), "b");
    let mut bench = bench.restart_the_hub().await;
    let view = bench.controls();
    assert!(view.activity.stale);
    assert_eq!(view.activity.status, ChatStatus::Working);
    assert_eq!(bench.sent(), [("b".into(), PromptState::Uncertain)]);
    assert_eq!(bench.still_queued(), ["c".into()]);

    bench.accepts("b");
    bench.ends_its_turn(1);
    bench.connect().await;
    let after = bench.delivery().await;
    assert_eq!(after.id.as_str(), "c");
    assert!(after.opening.run > before.opening.run, "a restart must not reuse a run number");
    assert_eq!(bench.log(), ["a sent", "a taken", "b sent", "b taken", "turn ended: Success", "c sent"]);
}

#[tokio::test]
async fn reopening_after_an_offline_close_cant_let_a_prompt_pass_the_stop_even_after_a_restart() {
    let mut bench = Bench::running_a().await;
    bench.ends_its_turn(1);
    bench.settled().await;
    bench.disconnect().await;
    bench.chat.close_anyway().await.unwrap();
    assert_eq!(bench.saved().control, ScheduleControl::Stopping { failed: None, by: StoppedBy::Person });
    let mut bench = bench.restart_the_hub().await;
    bench.chat.reopen().await.unwrap();
    bench.queue("later").await;
    bench.connect().await;
    bench.told_to_stop().await;
    bench.agent_goes(1);
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    assert_eq!(bench.saved().control, ScheduleControl::Stopped);
    bench.send_to_worker("fresh").await;
    assert_eq!(bench.saved_queue(), [queued("later"), pending("fresh")]);
}

#[tokio::test]
async fn a_worker_that_lost_a_turn_interrupts_it_and_isnt_sent_its_prompt_again() {
    let mut bench = Bench::running_a().await;
    bench.queue("c").await;
    bench.disconnect().await;
    bench.worker.restart();
    bench.connect().await;
    bench.until("the new worker's events to open", |view| view.delivery.waiting == Some(Waiting::Replay)).await;
    assert_eq!(bench.saved().control, ScheduleControl::Active, "a lost connection alone proves nothing");

    bench.runs(Execution::without_an_agent());
    let view = bench.caught_up().await;
    assert_eq!((view.activity.status, view.delivery.suspended), (ChatStatus::Failed, Some(Suspension::Interrupted)));
    assert_eq!(bench.disposition("a"), Disposition::Delivered);
    assert_eq!(bench.log(), ["a sent", "a taken", "agent exited: WorkerLost"]);
    bench.send_to_worker("d").await;
}

#[tokio::test]
async fn a_worker_lost_between_a_turns_end_and_idle_keeps_the_outcome_and_the_queue_goes_on() {
    let mut bench = Bench::running_a().await;
    bench.queue("c").await;
    bench.turn_ends(TurnOutcome::Success);
    bench.settled().await;
    assert_eq!(bench.saved_queue(), [queued("c")], "the foreground isn't free yet");

    bench.lose_the_worker().await;
    let delivery = bench.next_is("c", Intent::SeparateTurn).await;
    assert_eq!(bench.saved().control, ScheduleControl::Active);
    let ended = ["a sent", "a taken", "turn ended: Success", "agent exited: WorkerLost", "c sent"];
    assert_eq!(bench.log(), ended);

    bench.runs(on(delivery.opening.run.get(), &run().selection, running()));
    bench.accepts_on(delivery.opening.run.get(), "c");
    bench.settled().await;
    bench.lose_the_worker().await;
    bench.settled().await;
    assert_eq!(bench.saved().control, ScheduleControl::Failed { why: Failure::Interrupted }, "c's turn hadn't ended");
}

#[tokio::test]
async fn a_worker_lost_with_a_command_in_the_background_holds_the_queue_and_with_only_a_wait_doesnt() {
    for (kind, held) in [(TaskKind::Command, true), (TaskKind::Wait, false)] {
        let mut bench = Bench::running_a().await;
        bench.turn_ends(TurnOutcome::Success);
        bench.runs(Execution { tasks: vec![AgentTask::new("task", kind)], ..idle() });
        bench.settled().await;
        bench.disconnect().await;
        bench.queue("c").await;

        let mut bench = bench.back(Back::ToANewWorker).await;
        if held {
            bench.settled().await;
            assert_eq!(bench.saved().control, ScheduleControl::Failed { why: Failure::Interrupted });
            assert_eq!(bench.saved_queue(), [queued("c")]);
        } else {
            bench.next_is("c", Intent::SeparateTurn).await;
            assert_eq!(bench.saved().control, ScheduleControl::Active);
        }
    }
}

#[tokio::test]
async fn a_worker_lost_after_a_failed_turn_leaves_the_real_cause() {
    let mut bench = Bench::running_a().await;
    bench.turn_ends(TurnOutcome::Error);
    bench.settled().await;
    bench.lose_the_worker().await;
    bench.settled().await;
    let why = Failure::Turn { errors: vec!["usage limit".into()] };
    assert_eq!(bench.saved().control, ScheduleControl::Failed { why });
}

#[tokio::test]
async fn a_chat_with_only_a_queued_prompt_isnt_deleted_as_unused_even_once_reopened() {
    let deleted = |bench: &Bench| bench.store.delete_unused_chat(&"s".into()).unwrap().is_some();
    assert!(deleted(&Bench::offline().await), "nothing was queued in it");

    let bench = Bench::offline().await;
    bench.queue("c").await;
    assert!(!deleted(&bench));
    bench.chat.close_anyway().await.unwrap();
    assert!(!deleted(&bench));
    bench.chat.reopen().await.unwrap();
    assert!(!deleted(&bench));
    let bench = bench.restart_the_hub().await;
    assert!(!deleted(&bench));

    assert_eq!(bench.saved_queue(), [queued("c")]);
    assert!(bench.log().is_empty(), "only its queue says it's used");
}

#[tokio::test]
async fn a_failed_commit_leaves_the_same_chat_ready_to_record_the_answer_again() {
    let mut bench = Bench::running_a().await;
    bench.send_to_worker("b").await;
    bench.queue("c").await;
    bench.settled().await;
    let before = bench.saved();

    // Let every statement succeed, including the cursor write. Only COMMIT sees the missing chat.
    bench
        .store
        .holding_writes()
        .execute_batch(
            "CREATE TABLE missing (chat TEXT REFERENCES chats(id) DEFERRABLE INITIALLY DEFERRED);
         CREATE TRIGGER refuse AFTER INSERT ON scheduled_sessions BEGIN
             INSERT INTO missing VALUES ('absent');
         END;",
        )
        .unwrap();
    bench.accepts("b");
    assert!(matches!(bench.lost().await, Lost::Events(ProcessingError::Handler { cause: Error::Internal, .. })));
    bench.until("the old queue after disconnect", |view| view.activity.stale).await;
    assert_eq!(bench.sent(), [("b".into(), PromptState::Uncertain)]);
    assert_eq!(bench.still_queued(), ["c".into()]);
    assert_eq!(bench.saved(), before);
    assert_eq!(bench.saved_queue(), [pending("b"), queued("c")]);

    bench.store.holding_writes().execute_batch("DROP TRIGGER refuse").unwrap();
    bench.connect().await;
    bench.until("the replayed answer", |view| !view.activity.stale && !view.delivery.has_pending).await;
    assert!(bench.sent().is_empty());
    assert_eq!(bench.still_queued(), ["c".into()]);
    assert_eq!(bench.disposition("b"), Disposition::Delivered);
    assert_eq!(bench.log(), ["a sent", "a taken", "b sent", "b taken"]);
}

#[tokio::test]
async fn missing_output_warns_once_withdraws_pending_input_and_leaves_the_queue_stopped() {
    let mut bench = Bench::running_a().await;
    bench.queue("later").await;
    bench.disconnect().await;
    bench.send("pending").await;
    bench.report(WorkerEvent::OutputLost);
    bench.report(WorkerEvent::RunExited {
        run: RunId::new(1),
        requested: true,
        during_a_turn: true,
        exit: RunExit::default(),
    });
    bench.runs(Execution::without_an_agent());
    bench.connect().await;
    bench.told_to_stop().await;
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;

    let mut bench = bench.restart_the_hub().await;
    bench.connect().await;
    assert_eq!(bench.caught_up().await.activity.status, ChatStatus::Stopped);
    assert_eq!(bench.saved_queue(), [queued("later")]);
    let log = bench.store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap();
    let mut warnings = log.iter().filter_map(|event| {
        let EventBody::Notice { level: NoticeLevel::Warning, message, .. } = &event.body else { return None };
        Some(message)
    });
    assert!(warnings.next().unwrap().contains("output is missing"));
    assert!(warnings.next().is_none());
    assert_eq!(bench.log()[4..], ["pending dropped", "agent exited: Requested"]);
    bench.send_to_worker("new").await;
}
