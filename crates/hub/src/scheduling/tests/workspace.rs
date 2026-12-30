//! Workspace operations and chat decisions meet at the SQLite commit.

use protocol::event::{EventBody, ExitReason, TurnOutcome};
use protocol::model::{RunId, SetupStatus, StoppedBy, WorkspaceStatus};
use protocol::worker::executions::{EndRunOutcome, Execution, RunExit, StopRequest, WorkerEvent};
use test_worker::ExecutionCommand;
use waiting::task::for_signal;

use super::super::{Attempt, ChatStatus, Disposition, Ending, Hold, ScheduleControl, SubmitError, Timing, Waiting};
use super::bench::{Bench, claude, codex, idle, pending, queued, running, submission};
use crate::lifecycle::{Action, Change, Evidence, Input, Phase, Risks, Work, WorkspaceHandle};
use crate::store::StoreError;

impl Bench {
    async fn lifecycle(&self) -> WorkspaceHandle {
        self.owners.workspace(&self.store, &"w".into(), || [claude(), codex()].into()).await.unwrap()
    }
}

impl WorkspaceHandle {
    fn current(&self) -> Action {
        self.view().borrow().action().unwrap()
    }

    async fn change(&self, input: Input) -> Change {
        self.apply(input).await.unwrap().unwrap()
    }

    async fn report(&self, evidence: Evidence) -> Change {
        self.change(Input::Observed(self.current(), evidence)).await
    }

    async fn phase(&self, phase: Phase) {
        for_signal("the workspace to advance", self.view().wait_for(|v| v.action().is_some_and(|a| a.phase == phase)))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn only_the_current_setup_can_release_prompts_even_when_it_fails() {
    let mut b = Bench::new().await;
    let workspace = b.lifecycle().await;
    let first = workspace.change(Input::StartSetup).await.view.setup_attempt().unwrap();
    workspace.change(Input::SetupEnded(first, Some(0))).await;
    let next = workspace.change(Input::StartSetup).await.view.setup_attempt().unwrap();
    b.queue("later").await;
    b.settled().await;
    assert_eq!(b.saved_queue(), [queued("later")]);
    b.send("a").await;
    b.send("b").await;
    b.settled().await;
    assert_eq!(b.controls().delivery.waiting, Some(Waiting::Held(Hold::SetupRunning)));
    assert_eq!(b.controls().activity.status, ChatStatus::Preparing);
    assert_eq!(b.log(), ["a sent", "b sent"]);
    assert_eq!(b.saved_queue(), [queued("later"), pending("a"), pending("b")]);
    assert!(workspace.apply(Input::StartSetup).await.unwrap().is_none());
    assert!(workspace.apply(Input::SetupEnded(first, Some(0))).await.unwrap().is_none());
    assert_eq!(b.saved().hold, Some(Hold::SetupRunning));

    let ended = workspace.change(Input::SetupEnded(next, Some(7))).await;
    assert_eq!(ended.view.setup, SetupStatus::Failed { code: Some(7) });
    b.start_of("a").await;
    assert_eq!(b.saved().control, ScheduleControl::Active);
    assert_eq!(b.saved().hold, None);
    b.runs(running());
    b.accepts("a");
    b.start_of("b").await;
    b.accepts("b");
    b.ends_its_turn(1);
    b.start_of("later").await;
    let warned = b.log().iter().filter(|said| said.contains("setup didn't finish")).count();
    assert_eq!(warned, 1, "{:?}", b.log());
}

#[tokio::test]
async fn a_workspace_recovers_setup_but_never_revives_the_prompt_stopped_while_it_waited() {
    let b = Bench::offline().await;
    let old = b.lifecycle().await;
    let attempt = old.change(Input::StartSetup).await.view.setup_attempt().unwrap();
    b.send("a").await;
    b.queue("later").await;
    b.chat.stop(StoppedBy::Person).await.unwrap();
    assert_eq!(b.saved().control, ScheduleControl::Stopped);
    assert_eq!(b.disposition("a"), Disposition::Ended { how: Ending::Withdrawn(Attempt::NotDelivered) });

    let mut b = b.restart_the_hub().await;
    assert!(matches!(old.apply(Input::StartSetup).await, Err(SubmitError::Closing)));
    let workspace = b.lifecycle().await;
    assert_eq!(workspace.view().borrow().setup_attempt(), Some(attempt));
    workspace.change(Input::SetupEnded(attempt, Some(0))).await;
    b.connect().await;
    b.caught_up().await;
    b.send_to_worker("fresh").await;
    assert_eq!(b.saved_queue(), [queued("later"), pending("fresh")]);
    assert_eq!(b.log(), ["a sent", "a dropped", "fresh sent"]);
}

#[tokio::test]
async fn a_warning_includes_an_unopened_chat_and_releases_only_the_winning_claim() {
    let b = Bench::beside_other_chats().await;
    b.submits("t", "pending", Timing::Now).unwrap();
    let (one, two) = tokio::join!(b.lifecycle(), b.lifecycle());
    let (a, both) = tokio::join!(one.apply(Input::Archive), two.apply(Input::Archive));
    assert_ne!(a.unwrap().is_some(), both.unwrap().is_some());
    let first = one.current();
    assert_eq!(two.current(), first);
    assert!(b.submits("t", "late", Timing::Now).is_err());
    b.submits("u", "elsewhere", Timing::Now).unwrap();

    let checked = two.report(Evidence::Inspected { files_at_risk: true }).await;
    assert_eq!(
        checked.warning,
        Some(Risks { files: true, work: vec![("s".into(), Work::Turn), ("t".into(), Work::Prompt)] })
    );
    assert_eq!(b.workspace(), WorkspaceStatus::Ready);
    assert_eq!(b.saved().control, ScheduleControl::Active);
    one.change(Input::Archive).await;
    assert!(two.apply(Input::Observed(first, Evidence::Blocked)).await.unwrap().is_none());
    assert_eq!(b.workspace(), WorkspaceStatus::Archiving);
}

#[tokio::test]
async fn shutdown_waits_for_a_warm_run_and_for_the_hub_to_record_its_exit() {
    let mut b = Bench::running_a().await;
    b.queue("later").await;
    let workspace = b.lifecycle().await;
    workspace.change(Input::ArchiveAnyway).await;
    assert_eq!(b.saved().control, ScheduleControl::Active);
    workspace.report(Evidence::AdmissionClosed).await;
    b.told_to_stop().await;
    b.runs(idle());
    b.report(WorkerEvent::Stopped);
    let run = RunId::new(1);
    assert_eq!(b.commanded().await.command, ExecutionCommand::Stop(StopRequest::End(run)));

    let waiting = workspace.report(Evidence::Drained).await;
    assert_eq!(waiting.view.action().unwrap().phase, Phase::Recording);
    assert!(workspace.apply(Input::Observed(workspace.current(), Evidence::Verified)).await.unwrap().is_none());
    b.agent_goes(1);
    b.report(WorkerEvent::EndRunCompleted { run, outcome: EndRunOutcome::Gone });
    workspace.phase(Phase::Script).await;
    workspace.report(Evidence::ScriptEnded { succeeded: true }).await;
    workspace.report(Evidence::Verified).await;
    assert_eq!(b.workspace(), WorkspaceStatus::Archiving);
    workspace.report(Evidence::RemovalConfirmed).await;
    assert_eq!(b.workspace(), WorkspaceStatus::Archived);

    workspace.change(Input::Restore).await;
    let ready = workspace.report(Evidence::Restored).await.view;
    assert_eq!((ready.status, ready.setup), (WorkspaceStatus::Ready, SetupStatus::Running));
    workspace.change(Input::SetupEnded(ready.setup_attempt().unwrap(), Some(0))).await;
    assert_eq!(b.saved_queue(), [queued("later")]);
    assert_eq!(b.saved().control, ScheduleControl::Stopped);
}

#[tokio::test]
async fn archiving_records_a_cancelled_reply_at_the_exit_when_the_agent_cannot_finish_the_turn() {
    let mut bench = Bench::running_a().await;
    let workspace = bench.lifecycle().await;
    workspace.change(Input::ArchiveAnyway).await;
    workspace.report(Evidence::AdmissionClosed).await;
    bench.told_to_stop().await;

    bench.report(WorkerEvent::RunExited {
        run: RunId::new(1),
        requested: true,
        during_a_turn: true,
        exit: RunExit::default(),
    });
    bench.runs(Execution::without_an_agent());
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;

    let id = "s".into();
    assert_eq!(bench.store.activity(&id).unwrap().reply, Some(TurnOutcome::Cancelled));
    let reply = crate::store::tests::chat_meta(&bench.store, &id).reading.reply_seq;
    let events = bench.store.read_events(&id, reply, 1, u64::MAX, false).unwrap();
    assert_eq!(events[0].seq, reply);
    assert!(matches!(events[0].body, EventBody::AgentExited { reason: ExitReason::Requested, .. }));
}

#[tokio::test]
async fn archiving_withdraws_pending_input_in_a_chat_that_has_no_task() {
    let b = Bench::beside_other_chats().await;
    b.submits("t", "pending", Timing::Now).unwrap();
    b.submits("t", "later", Timing::Later).unwrap();
    let workspace = b.lifecycle().await;
    workspace.change(Input::ArchiveAnyway).await;
    workspace.report(Evidence::AdmissionClosed).await;

    waiting::task::wait("the workspace to stop a chat before a caller opens it", || {
        b.store.saved_schedule(&"t".into()).unwrap().control == ScheduleControl::Stopped
    })
    .await;
    let other = b.owners.open(&b.store, &"t".into(), || [claude()].into()).await.unwrap();
    let saved = b.store.saved_schedule(&"t".into()).unwrap();
    assert_eq!(saved.queue.len(), 1);
    assert_eq!(saved.queue[0].id.as_str(), "later");
    assert!(other.submit(submission("new", Timing::Now)).await.is_err());
}

#[tokio::test]
async fn a_failed_write_cannot_publish_or_leave_an_archive_claim_behind() {
    let b = Bench::new().await;
    let workspace = b.lifecycle().await;
    let view = workspace.view();
    b.store
        .holding_writes()
        .execute_batch(
            "CREATE TEMP TRIGGER refuse BEFORE INSERT ON workspace_progress BEGIN SELECT RAISE(ABORT, 'phase'); END",
        )
        .unwrap();
    assert!(workspace.apply(Input::Archive).await.is_err());
    assert!(!view.has_changed().unwrap());
    assert_eq!(b.workspace(), WorkspaceStatus::Ready);
    b.store.holding_writes().execute_batch("DROP TRIGGER refuse").unwrap();
    workspace.change(Input::Archive).await;
    assert_eq!(b.workspace(), WorkspaceStatus::Archiving);
}

#[tokio::test]
async fn restart_during_archive_keeps_the_claim_and_never_accepts_a_result_from_a_previous_phase() {
    let b = Bench::offline().await;
    b.queue("later").await;
    let workspace = b.lifecycle().await;
    workspace.change(Input::Archive).await;
    workspace.report(Evidence::Inspected { files_at_risk: false }).await;
    let closing = workspace.current();
    assert_eq!(closing.phase, Phase::ClosingAdmission);
    workspace.report(Evidence::AdmissionClosed).await;
    waiting::task::wait("the chat to stop", || b.saved().control == ScheduleControl::Stopped).await;
    workspace.report(Evidence::Drained).await;
    let script = workspace.current();

    let b = b.restart_the_hub().await;
    let workspace = b.lifecycle().await;
    assert_eq!(workspace.current(), script);
    assert!(workspace.apply(Input::Observed(closing, Evidence::Blocked)).await.unwrap().is_none());
    assert!(b.chat.submit(submission("early", Timing::Now)).await.is_err());
    workspace.report(Evidence::ScriptEnded { succeeded: false }).await;
    assert_eq!(b.workspace(), WorkspaceStatus::Archiving);
    workspace.report(Evidence::Usable).await;
    assert_eq!(b.workspace(), WorkspaceStatus::Ready);
    assert_eq!(b.saved().control, ScheduleControl::Stopped);
    assert_eq!(b.saved_queue(), [queued("later")]);
}

#[tokio::test]
async fn a_disconnected_idle_agent_cannot_rule_out_work_at_risk_until_its_worker_is_back() {
    let mut b = Bench::running_a().await;
    b.runs(idle());
    b.settled().await;
    b.disconnect().await;
    let workspace = b.lifecycle().await;
    workspace.change(Input::Archive).await;
    let checked = workspace.report(Evidence::Inspected { files_at_risk: false }).await;
    assert_eq!(checked.warning, Some(Risks { files: false, work: vec![("s".into(), Work::Unknown)] }));
    assert_eq!(b.workspace(), WorkspaceStatus::Ready);

    assert!(matches!(b.chat.close().await, Err(SubmitError::Store(StoreError::WorkAtRisk))));
    b.connect().await;
    b.caught_up().await;
    b.chat.close().await.unwrap();
    b.chat.close().await.expect("closing again while it stops is harmless");
}

#[tokio::test]
async fn an_agent_being_started_without_a_prompt_is_work_at_risk_even_once_its_worker_disconnects() {
    let mut b = Bench::new().await;
    let chat = b.chat.clone();
    let _starting = tokio::spawn(async move { chat.start_agent().await });
    b.asked().await;
    b.disconnect().await;
    let workspace = b.lifecycle().await;
    workspace.change(Input::Archive).await;
    let checked = workspace.report(Evidence::Inspected { files_at_risk: false }).await;
    assert_eq!(checked.warning, Some(Risks { files: false, work: vec![("s".into(), Work::Turn)] }));
}

#[tokio::test]
async fn a_restart_keeps_the_workers_shutdown_report_while_the_chat_replays_its_last_events() {
    let mut b = Bench::running_a().await;
    b.send_to_worker("steer").await;
    let workspace = b.lifecycle().await;
    workspace.change(Input::ArchiveAnyway).await;
    workspace.report(Evidence::AdmissionClosed).await;
    b.told_to_stop().await;
    b.disconnect().await;
    workspace.report(Evidence::Drained).await;
    assert_eq!(workspace.current().phase, Phase::Recording);

    let mut b = b.restart_the_hub().await;
    let workspace = b.lifecycle().await;
    assert_eq!(workspace.current().phase, Phase::Recording);
    b.accepts("steer");
    b.agent_goes(1);
    b.report(WorkerEvent::Stopped);
    b.connect().await;
    workspace.phase(Phase::Script).await;
    assert_eq!(b.saved().control, ScheduleControl::Stopped);
    assert_eq!(b.saved().handoff, None);
    assert_eq!(b.log().iter().filter(|line| *line == "steer taken").count(), 1);
}
