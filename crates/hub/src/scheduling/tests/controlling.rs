//! Changes of goal and starts with no prompt. Each is recorded only as the agent says it went.

use protocol::capability::Claimed;
use protocol::capability::turns::{Goal, GoalAction, GoalStatus};
use protocol::client::agent::GoalChange;
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{RunId, Seq, StoppedBy};
use protocol::worker::sessions::{ControlOutcome, ControlRequest, Execution, Said, StopRequest, WorkerEvent};
use test_worker::SessionCommand;
use tokio::task::JoinHandle;
use waiting::task::for_signal;

use super::super::{ControlError, SessionControl, Waiting};
use super::bench::{Bench, claude, codex, idle};
use crate::lifecycle::{Evidence, Input};

pub(super) const RUN: RunId = RunId::new(1);

pub(super) type Asking = JoinHandle<Result<(), ControlError>>;

pub(super) async fn answer(asking: Asking) -> Result<(), ControlError> {
    for_signal("whoever asked to hear", asking).await.unwrap()
}

impl Bench {
    /// The next command to reach the worker, which has to be a control.
    pub(super) async fn asked(&mut self) -> ControlRequest {
        let SessionCommand::Control(request) = self.commanded().await.command else { panic!("not a control") };
        *request
    }

    /// Repeats what was asked as the worker does.
    pub(super) fn completes(&self, asked: ControlRequest, outcome: ControlOutcome) {
        let ControlRequest { id, run, control, without_secrets, .. } = asked;
        self.report(WorkerEvent::ControlCompleted { id, run, control: without_secrets.or(control), outcome });
    }

    pub(super) fn bodies(&self) -> Vec<EventBody> {
        let events = self.store.read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false).unwrap();
        events.into_iter().map(|event| event.body).collect()
    }

    pub(super) fn says(&self, body: EventBody) {
        let said = Box::new(Said { body, timing: None, raw: None, files: Vec::new() });
        self.report(WorkerEvent::Said { run: RUN, said });
    }

    fn changes_goal(&self, change: GoalChange) -> Asking {
        let chat = self.chat.clone();
        tokio::spawn(async move { chat.change_goal(change).await })
    }

    fn starts_an_agent(&self) -> Asking {
        let chat = self.chat.clone();
        tokio::spawn(async move { chat.start_agent().await })
    }
}

fn goal(status: GoalStatus) -> Goal {
    Goal {
        reply: Some("reply".into()),
        blocked_at: None,
        created_at: Some(1),
        objective: "Fix the build".into(),
        status,
        budget_tokens: None,
        used_tokens: 0,
        used_seconds: None,
        turns: None,
    }
}

async fn with_goals() -> Bench {
    let mut described = claude();
    described.capabilities.turns.goals = Some(Claimed {});
    let mut bench = Bench::offline_with([described, codex()]).await;
    bench.connect().await;
    bench.caught_up().await;
    bench
}

fn start_goal() -> GoalChange {
    GoalChange::Start { objective: " Fix the build ".into(), budget_tokens: None }
}

fn able(mut execution: Execution) -> Execution {
    execution.run.as_mut().unwrap().capabilities.as_mut().unwrap().turns.goals = Some(Claimed {});
    execution
}

#[tokio::test]
async fn a_goal_starts_an_agent_and_resuming_a_blocked_one_settles_it_and_lets_a_stopped_chat_go_on() {
    let mut bench = with_goals().await;
    let starting = bench.changes_goal(start_goal());
    let asked = bench.asked().await;
    let launched = asked.launch.as_ref().unwrap().opening.run;
    assert_eq!(launched, asked.run);
    bench.until("the chat to show the goal handoff", |view| view.waiting == Some(Waiting::Handoff)).await;
    bench.runs(able(super::bench::on(launched.get(), &super::bench::run().selection, idle())));
    bench.completes(asked, ControlOutcome::Done);
    answer(starting).await.unwrap();

    let blocked = goal(GoalStatus::Blocked);
    let body = EventBody::GoalBlocked { goal: Box::new(blocked.clone()), resolution: None };
    let said = Box::new(Said { body, timing: None, raw: None, files: Vec::new() });
    bench.report(WorkerEvent::Said { run: launched, said });
    bench.request_stop().await;
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    assert_eq!(bench.saved().control, SessionControl::Stopped);

    let resuming = bench.changes_goal(GoalChange::Resume { target: blocked.target() });
    let asked = bench.asked().await;
    assert!(asked.launch.is_none(), "it's still running");
    bench.completes(asked, ControlOutcome::Done);
    answer(resuming).await.unwrap();
    assert_eq!(bench.saved().control, SessionControl::Active);
    let settled = bench.bodies().into_iter().find_map(|body| {
        let EventBody::GoalResolved { resolution, .. } = body else { return None };
        Some(resolution.action)
    });
    assert_eq!(settled, Some(GoalAction::Resumed));
}

#[tokio::test]
async fn an_agent_that_doesnt_do_goals_is_never_asked() {
    let bench = Bench::running_a().await;
    assert!(matches!(answer(bench.changes_goal(start_goal())).await, Err(ControlError::Submit(_))));
}

#[tokio::test]
async fn stop_withdraws_what_hasnt_gone_and_cuts_off_what_has() {
    let mut bench = with_goals().await;
    bench.disconnect().await;
    let waiting = bench.changes_goal(start_goal());
    bench.until("it to wait for a worker", |view| view.waiting == Some(Waiting::Connection)).await;
    bench.chat.stop(StoppedBy::Person).await.unwrap();
    assert!(matches!(answer(waiting).await, Err(ControlError::Stopped)));

    bench.connect().await;
    bench.caught_up().await;
    bench.told_to_stop().await;
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    let sent = bench.changes_goal(start_goal());
    let asked = bench.asked().await;
    assert_eq!((asked.launch.is_some(), bench.saved().control), (true, SessionControl::Stopped));
    bench.request_stop().await;
    bench.completes(asked, ControlOutcome::Unconfirmed("the chat was stopped".into()));
    bench.report(WorkerEvent::Stopped);
    assert!(matches!(answer(sent).await, Err(ControlError::Unconfirmed(_))));
    bench.settled().await;
    assert_eq!(bench.saved().control, SessionControl::Stopped);
}

#[tokio::test]
async fn stop_in_a_stopped_chat_is_kept_for_a_goal_whose_outcome_went_with_the_connection() {
    for (launches, restarts) in [(true, false), (false, false), (true, true)] {
        let mut bench = if launches { with_goals().await } else { Bench::running_a().await };
        if launches {
            bench.chat.stop(StoppedBy::Person).await.unwrap();
        } else {
            bench.turn_ends(TurnOutcome::Success);
            bench.runs(able(idle()));
            bench.request_stop().await;
            bench.report(WorkerEvent::Stopped);
            bench.settled().await;
        }
        let sent = bench.changes_goal(start_goal());
        let asked = bench.asked().await;
        assert_eq!(asked.launch.is_some(), launches);
        bench.disconnect().await;
        assert!(matches!(answer(sent).await, Err(ControlError::Unconfirmed(_))));
        assert_eq!(bench.saved().control, SessionControl::Stopped);
        bench.chat.stop(StoppedBy::Person).await.unwrap();
        if restarts {
            bench = bench.restart_the_hub().await;
        }

        bench.completes(asked, ControlOutcome::Done);
        bench.connect().await;
        bench.told_to_stop().await;
        bench.report(WorkerEvent::Stopped);
        bench.settled().await;
        assert_eq!(bench.saved().control, SessionControl::Stopped);

        bench.chat.stop(StoppedBy::Person).await.unwrap();
        assert_eq!(bench.saved().control, SessionControl::Stopped, "there's nothing left to stop");
        bench.disconnect().await;
        bench.chat.worker_gone().await.unwrap();
        bench.chat.stop(StoppedBy::Person).await.unwrap();
        assert_eq!(bench.saved().control, SessionControl::Stopped, "no worker is started to be told");
    }
}

#[tokio::test]
async fn closing_or_archiving_a_stopped_chat_ends_the_agent_that_a_goal_starts_meanwhile() {
    for archives in [false, true] {
        let mut bench = with_goals().await;
        bench.chat.stop(StoppedBy::Person).await.unwrap();
        let starting = bench.changes_goal(start_goal());
        let asked = bench.asked().await;
        assert_eq!(bench.saved().control, SessionControl::Stopped);
        if archives {
            let agents = || [claude(), codex()].into();
            let workspace = bench.owners.workspace(&bench.store, &"w".into(), agents).await.unwrap();
            workspace.apply(Input::ArchiveAnyway).await.unwrap().unwrap();
            let action = workspace.view().borrow().action().unwrap();
            workspace.apply(Input::Observed(action, Evidence::AdmissionClosed)).await.unwrap().unwrap();
        } else {
            bench.chat.close().await.unwrap();
        }

        let run = asked.run;
        bench.completes(asked, ControlOutcome::Done);
        answer(starting).await.unwrap();
        bench.runs(able(super::bench::on(run.get(), &super::bench::run().selection, idle())));
        assert_eq!(bench.commanded().await.command, SessionCommand::Stop(StopRequest::End(run)));
        assert_eq!(bench.saved().control, SessionControl::Stopped);
    }
}

#[tokio::test]
async fn an_agent_started_by_itself_says_in_the_chat_why_it_couldnt() {
    let mut bench = Bench::new().await;
    let starting = bench.starts_an_agent();
    let asked = bench.asked().await;
    assert!(asked.launch.is_some() && asked.control.is_none());
    bench.completes(asked, ControlOutcome::Refused("no such program".into()));
    assert!(matches!(answer(starting).await, Err(ControlError::Refused(_))));
    assert_eq!(bench.log(), ["agent exited: StartFailed"]);

    let bench = Bench::running_a().await;
    answer(bench.starts_an_agent()).await.unwrap();
}
