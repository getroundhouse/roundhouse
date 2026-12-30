//! A chat keeps one scheduler until the last caller and the last obligation are gone.

use std::future::poll_fn;
use std::pin::{Pin, pin};
use std::sync::mpsc;
use std::task::Poll;

use protocol::model::{DeviceId, RunId, StoppedBy};
use protocol::worker::executions::{EndRunOutcome, Execution, StopRequest, WorkerEvent};
use rusqlite::functions::FunctionFlags;
use test_worker::ExecutionCommand;
use tokio::sync::oneshot;
use waiting::task::for_signal;

use super::super::{Attempt, Hold, Refusal, ScheduleControl, SubmitError, Timing};
use super::bench::{Bench, busy, idle, pending, queued, submission, withdrawn};
use crate::hub::tests::hub_in;
use crate::store::{Store, StoreError};

#[tokio::test]
async fn concurrent_callers_share_one_queue() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let id = "s".into();
    let (a, b) = tokio::join!(hub.scheduler(&id), hub.scheduler(&id));
    let (a, b) = (a.unwrap(), b.unwrap());
    assert!(a.asks.same_channel(&b.asks));
    a.submit(submission("a", Timing::Now)).await.unwrap();
    b.stop(StoppedBy::Person).await.unwrap();
    assert!(hub.store().saved_schedule(&id).unwrap().queue.is_empty());
    hub.stop().await;
    assert!(matches!(a.stop(StoppedBy::Person).await, Err(SubmitError::Closing)));
    assert!(matches!(hub.scheduler(&id).await, Err(SubmitError::Closing)));
}

#[tokio::test]
async fn closing_a_used_chat_withdraws_pending_input_and_releases_the_task_with_the_last_handle() {
    let b = Bench::offline().await;
    b.send("a").await;
    b.queue("later").await;
    let mut work = b.owners.observe_work(&"s".into()).unwrap();
    let before = b.saved();
    assert!(matches!(b.chat.close().await, Err(SubmitError::Store(StoreError::WorkAtRisk))));
    assert_eq!(b.saved(), before);
    b.send("sent since").await;
    b.chat.close_anyway().await.unwrap();
    assert_eq!(b.saved_queue(), [queued("later")]);
    assert_eq!(b.saved().hold, Some(Hold::ChatClosed));
    assert_eq!(b.saved().control, ScheduleControl::Stopped);
    assert!(b.chat.submit(submission("too soon", Timing::Now)).await.is_err());
    drop(b.chat);
    for_signal("the closed chat to leave memory", async { while work.changed().await.is_ok() {} }).await;
    let id = "s".into();
    let reopened = b.owners.open(&b.store, &id, || [super::bench::claude()].into()).await.unwrap();
    reopened.reopen().await.unwrap();
    reopened.close().await.expect("a held queue alone isn't work");
    reopened.reopen().await.unwrap();
    reopened.submit(submission("fresh", Timing::Now)).await.unwrap();
    let saved = b.store.saved_schedule(&id).unwrap();
    assert_eq!(saved.hold, None);
    assert_eq!(saved.queue.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["later", "fresh"]);
}

#[tokio::test]
async fn a_file_that_arrives_after_reopening_cant_revive_the_withdrawn_prompt() {
    for warm in [false, true] {
        let mut b = if warm { Bench::running_a().await } else { Bench::new().await };
        b.wait_for_file("picture").await;
        b.chat.close_anyway().await.unwrap();
        b.chat.reopen().await.unwrap();
        b.chat.prepared("picture".into(), super::bench::run().selection).await.unwrap();
        if warm {
            b.told_to_stop().await;
            b.agent_goes(1);
            b.report(WorkerEvent::Stopped);
        }
        b.settled().await;
        assert_eq!(b.disposition("picture"), withdrawn(Attempt::NotDelivered));
        b.send_to_worker("fresh").await;
        assert_eq!(b.saved_queue(), [pending("fresh")]);
    }
}

#[tokio::test]
async fn reopening_while_stopping_keeps_the_task_and_never_withdraws_the_next_prompt() {
    let mut b = Bench::running_a().await;
    b.send_to_worker("blocked").await;
    b.runs(busy());
    b.blocks("blocked");
    b.settled().await;
    assert_eq!(b.saved_queue(), [pending("blocked")]);

    b.chat.close_anyway().await.unwrap();
    b.told_to_stop().await;
    assert!(b.saved_queue().is_empty());
    assert_eq!(b.log().last().unwrap(), "blocked dropped");
    let reopened = b.owners.open(&b.store, &"s".into(), || panic!("opened twice")).await.unwrap();
    reopened.reopen().await.unwrap();
    assert_eq!(b.saved().hold, None);
    assert!(matches!(
        reopened.submit(submission("b", Timing::Now)).await,
        Err(SubmitError::Refused(Refusal::Stopping))
    ));
    reopened.submit(submission("later", Timing::Later)).await.unwrap();
    reopened.close_anyway().await.unwrap();
    reopened.reopen().await.unwrap();
    b.runs(idle());
    b.report(WorkerEvent::Stopped);
    b.settled().await;
    reopened.submit(submission("b", Timing::Now)).await.unwrap();
    b.start_of("b").await;
    assert_eq!(b.saved_queue(), [queued("later"), pending("b")]);
}

#[tokio::test]
async fn a_failed_close_rolls_back_the_withdrawal_and_leaves_the_same_task_ready_to_try_again() {
    let b = Bench::offline().await;
    b.send("a").await;
    let before = b.saved();
    b.store
        .holding_writes()
        .execute_batch(
            "CREATE TEMP TRIGGER refuse BEFORE INSERT ON scheduled_sessions BEGIN SELECT RAISE(ABORT, 'stop'); END",
        )
        .unwrap();
    assert!(b.chat.close_anyway().await.is_err());
    assert_eq!(b.saved(), before);
    assert_eq!(b.log(), ["a sent"]);
    b.store.holding_writes().execute_batch("DROP TRIGGER refuse").unwrap();
    b.chat.close_anyway().await.unwrap();
    let b = b.restart_the_hub().await;
    assert_eq!(b.saved().hold, Some(Hold::ChatClosed));
    assert_eq!(b.saved().control, ScheduleControl::Stopped);
    assert_eq!(b.log(), ["a sent", "a dropped"]);
}
fn pause_insert(store: &Store, table: &str) -> (oneshot::Receiver<()>, mpsc::Sender<()>) {
    let (started, inside) = oneshot::channel();
    let started = std::cell::Cell::new(Some(started));
    let (go, wait) = mpsc::channel();
    let conn = store.holding_writes();
    conn.create_scalar_function("wait_before_commit", 0, FunctionFlags::SQLITE_UTF8, move |_| {
        if let Some(started) = started.take() {
            started.send(()).unwrap();
            wait.recv_timeout(waiting::LIMIT).unwrap();
        }
        Ok(1_i64)
    })
    .unwrap();
    conn.execute_batch(&format!(
        "CREATE TEMP TRIGGER held AFTER INSERT ON {table} BEGIN SELECT wait_before_commit(); END"
    ))
    .unwrap();
    (inside, go)
}

async fn pending_once(mut work: Pin<&mut impl Future>) {
    assert!(poll_fn(|cx| Poll::Ready(work.as_mut().poll(cx).is_pending())).await);
}

#[tokio::test]
async fn shutdown_waits_for_the_prompt_and_the_close_already_behind_it_even_with_a_handle_left() {
    let b = Bench::offline().await;
    let (inside, go) = pause_insert(&b.store, "scheduled_prompts");
    let chat = b.chat.clone();
    let sending = tokio::spawn(async move { chat.submit(submission("a", Timing::Now)).await });
    for_signal("the uncommitted prompt", inside).await.unwrap();
    assert!(b.saved().queue.is_empty());
    let mut refused = pin!(b.chat.close());
    pending_once(refused.as_mut()).await;
    let mut close = pin!(b.chat.close_anyway());
    pending_once(close.as_mut()).await;
    let mut finish = pin!(b.owners.finish());
    pending_once(finish.as_mut()).await;
    go.send(()).unwrap();
    for_signal("the hub to drain both writes", finish).await;
    sending.await.unwrap().unwrap();
    assert!(matches!(refused.await, Err(SubmitError::Store(StoreError::WorkAtRisk))));
    close.await.unwrap();
    assert_eq!(b.log(), ["a sent", "a dropped"]);
    assert_eq!(b.saved().hold, Some(Hold::ChatClosed));
    assert!(b.saved().queue.is_empty());
    assert!(b.chat.reopen().await.is_err());
}

#[tokio::test]
async fn a_replacement_connection_picks_up_after_the_answer_still_being_saved() {
    let mut b = Bench::running_a().await;
    b.send_to_worker("b").await;
    let (inside, go) = pause_insert(&b.store, "scheduled_sessions");
    b.accepts("b");
    for_signal("the uncommitted acceptance", inside).await.unwrap();

    b.connect().await;
    go.send(()).unwrap();

    b.caught_up().await;
    assert_eq!(b.log(), ["a sent", "a taken", "b sent", "b taken"]);
    b.send_to_worker("d").await;
}

#[tokio::test]
async fn shutdown_waits_for_the_cursor_so_a_replacement_cannot_write_an_older_one() {
    let mut b = Bench::offline().await;
    b.worker.say_nothing_of_what_it_has();
    let (inside, go) = pause_insert(&b.store, "scheduled_sessions");
    b.connect().await;
    for_signal("the uncommitted cursor", inside).await.unwrap();
    assert_eq!(b.saved().cursor, None);
    {
        let mut finish = pin!(b.owners.finish());
        pending_once(finish.as_mut()).await;
        go.send(()).unwrap();
        for_signal("the hub to let the record finish", finish).await;
    }
    let cursor = b.saved().cursor.unwrap();
    let b = b.restart_the_hub().await;
    b.chat.stop(StoppedBy::Person).await.unwrap();
    assert_eq!(b.saved().cursor, Some(cursor));
}

#[tokio::test]
async fn a_warm_agent_keeps_a_closed_chat_until_the_run_and_the_request_to_end_it_are_both_over() {
    let mut b = Bench::running_a().await;
    b.chat.close_anyway().await.unwrap();
    b.told_to_stop().await;
    b.runs(idle());
    b.report(WorkerEvent::Stopped);
    let run = RunId::new(1);
    assert_eq!(b.commanded().await.command, ExecutionCommand::Stop(StopRequest::End(run)));
    let mut work = b.owners.observe_work(&"s".into()).unwrap();
    b.agent_goes(1);
    b.settled().await;
    drop(b.chat);
    let held = b.owners.open(&b.store, &"s".into(), || panic!("the end request is outstanding")).await.unwrap();
    drop(held);
    b.worker.publish(&"s".into(), WorkerEvent::EndRunCompleted { run, outcome: EndRunOutcome::Gone });
    for_signal("the task to end", async { while work.changed().await.is_ok() {} }).await;
}

#[tokio::test]
async fn failing_to_end_a_closed_chats_agent_waits_for_a_person_even_across_a_restart() {
    let mut b = Bench::running_a().await;
    b.request_stop().await;
    b.runs(idle());
    b.report(WorkerEvent::Stopped);
    b.settled().await;
    b.chat.close_anyway().await.unwrap();
    let run = RunId::new(1);
    assert_eq!(b.commanded().await.command, ExecutionCommand::Stop(StopRequest::End(run)));
    b.report(WorkerEvent::EndRunCompleted { run, outcome: EndRunOutcome::Failed("still here".into()) });
    b.settled().await;
    let mut b = b.restart_the_hub().await;
    b.connect().await;
    b.caught_up().await;
    assert_eq!(
        b.saved().control,
        ScheduleControl::Stopping { failed: Some("still here".into()), by: StoppedBy::Person }
    );
    assert!(b.log().last().unwrap().contains("still here"));
    b.chat.reopen().await.unwrap();
    assert!(matches!(b.chat.submit(submission("b", Timing::Now)).await, Err(SubmitError::Refused(Refusal::Stopping))));
    b.request_stop().await;
    b.agent_goes(1);
    b.report(WorkerEvent::Stopped);
    b.settled().await;
    b.send_to_worker("b").await;
}

#[tokio::test]
async fn a_prompt_admitted_behind_reopen_keeps_the_task_after_the_last_caller_goes_away() {
    let b = Bench::offline().await;
    b.send("a").await;
    b.chat.close_anyway().await.unwrap();
    b.chat.reconsider().await.unwrap();
    let (inside, go) = pause_insert(&b.store, "scheduled_sessions");
    {
        let mut reopen = pin!(b.chat.reopen());
        pending_once(reopen.as_mut()).await;
        for_signal("the reopen to reach the database", inside).await.unwrap();
        let mut send = pin!(b.chat.submit(submission("fresh", Timing::Now)));
        pending_once(send.as_mut()).await;
    }
    let id = "s".into();
    let original = b.chat.asks.downgrade();
    drop(b.chat);
    go.send(()).unwrap();
    waiting::task::wait("the admitted prompt to be committed", || {
        !b.store.saved_schedule(&id).unwrap().queue.is_empty()
    })
    .await;
    let same = b.owners.open(&b.store, &id, || panic!("the admitted prompt needs the same owner")).await.unwrap();
    assert!(original.upgrade().unwrap().same_channel(&same.asks));
    same.reconsider().await.unwrap();
    assert_eq!(b.store.saved_schedule(&id).unwrap().queue[0].id.as_str(), "fresh");
}

#[tokio::test]
async fn a_delayed_connection_cannot_displace_a_newer_one_even_after_it_disconnects() {
    use crate::worker_link::WorkerLinkId;
    let mut b = Bench::offline().await;
    let old = WorkerLinkId::next();
    let previous = b.worker.connect();
    b.connect().await;
    b.caught_up().await;
    for disconnected in [false, true] {
        if disconnected {
            b.disconnect().await;
        }
        let lost = b.chat.connect_on(old, previous.client()).await.unwrap();
        assert!(for_signal("the delayed dial to stand down", lost).await.is_err());
        if !disconnected {
            b.send_to_worker("a").await;
        }
    }
}

#[tokio::test]
async fn a_held_queue_keeps_its_sending_device_without_a_resident_scheduler() {
    let mut b = Bench::offline().await;
    let id = "s".into();
    let device = DeviceId::from("studio");
    let mut prompt = submission("later", Timing::Later);
    prompt.device = Some(device.clone());
    b.chat.submit(prompt.clone()).await.unwrap();
    b.chat.stop(StoppedBy::Person).await.unwrap();
    let mut work = b.owners.observe_work(&id).unwrap();
    drop(b.chat);
    for_signal("the open chat to leave memory", async { while work.changed().await.is_ok() {} }).await;

    b.chat = b.owners.open(&b.store, &id, || [super::bench::claude()].into()).await.unwrap();
    assert!(b.chat.submit(prompt).await.unwrap().again);
    b.connect().await;
    b.chat.send_now("later".into()).await.unwrap();
    b.start_of("later").await;
    b.runs(super::bench::running());
    b.accepts("later");
    b.settled().await;
    let at = b.store.submitted(&id, &"later".into()).unwrap().unwrap().at.unwrap();
    assert_eq!(b.store.prompt_device(&id, at).unwrap(), Some(device));
}

#[tokio::test]
async fn a_warm_idle_run_keeps_reporting_until_its_exit_and_last_acknowledgement() {
    let b = Bench::running_a().await;
    b.ends_its_turn(1);
    b.settled().await;
    let id = "s".into();
    let mut work = b.owners.observe_work(&id).unwrap();
    assert_eq!(b.owners.running_chats(), 0);
    drop(b.chat);

    let report = |event| b.worker.publish(&id, event);
    report(WorkerEvent::ExecutionChanged(Box::new(super::bench::running_turn(2))));
    for_signal("autonomous work", work.wait_for(|work| work.running)).await.unwrap();
    assert_eq!(b.owners.running_chats(), 1);
    assert!(b.owners.keeps_awake());
    report(WorkerEvent::RunExited {
        run: RunId::new(1),
        requested: false,
        during_a_turn: true,
        exit: protocol::worker::executions::RunExit::default(),
    });
    for_signal("the exit to be acknowledged", b.worker.recorded()).await;
    assert_eq!(
        b.store.unfinished_chats(None).unwrap(),
        std::slice::from_ref(&id),
        "restart still owes the final report"
    );
    let last = report(WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
    for_signal("the scheduler to leave memory", async { while work.changed().await.is_ok() {} }).await;
    for_signal("the final idle report to be acknowledged", b.worker.recorded()).await;
    assert_eq!(b.store.saved_schedule(&id).unwrap().cursor, Some(last));
    assert!(b.store.unfinished_chats(None).unwrap().is_empty());
    assert!(!b.owners.keeps_awake());
}

#[tokio::test]
async fn another_chats_commit_wakes_the_scheduler_even_when_the_caller_immediately_leaves() {
    let b = Bench::new().await;
    b.submits("s", "follow", Timing::Now).unwrap();
    b.chat.wake();
    drop(b.chat);
    let command = for_signal("the committed prompt", b.worker.commanded()).await;
    let ExecutionCommand::Deliver(delivery) = command.command else { panic!("expected the follow-up") };
    assert_eq!(delivery.id.as_str(), "follow");
}
