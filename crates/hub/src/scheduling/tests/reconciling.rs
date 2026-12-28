//! After a reconnect, the worker's word on what it still has decides what goes again.

use protocol::model::StoppedBy;
use protocol::worker::sessions::{Execution, PromptFailure, WorkerEvent};
use rrpc::Error;

use super::super::{Attempt, Lost, PromptState, SessionStatus, Unconfirmed, Waiting};
use super::bench::{Bench, running, shown, starting, withdrawn};
use super::unconfirmed::unconfirmed;
use super::worker_loss::never_told;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Back {
    Reconnected,
    Restarted,
    ToANewWorker,
    RestartedToANewWorker,
}

impl Back {
    fn loses_the_worker(self) -> bool {
        matches!(self, Self::ToANewWorker | Self::RestartedToANewWorker)
    }
}

impl Bench {
    /// The worker takes another connection in place of the hub's, so what the hub sends next never gets there.
    pub(super) fn supersede(&self) {
        drop(self.worker.connect());
    }

    /// Once the hub has lost its connection.
    pub(super) async fn back(self, back: Back) -> Self {
        let restarts = matches!(back, Back::Restarted | Back::RestartedToANewWorker);
        let mut bench = if restarts { self.restart_the_hub().await } else { self };
        if back.loses_the_worker() {
            bench.worker.restart();
            bench.runs(Execution::without_an_agent());
        }
        bench.connect().await;
        bench
    }

    pub(super) fn log_of_b(&self) -> Vec<String> {
        self.log().into_iter().filter(|line| line.starts_with("b ")).collect()
    }
}

#[tokio::test]
async fn a_prompt_the_agent_hasnt_answered_for_holds_up_the_rest_until_someone_presses_stop() {
    for back in [Back::Reconnected, Back::Restarted] {
        let mut bench = Bench::new().await;
        bench.send_to_worker("b").await;
        bench.runs(starting());
        bench.settled().await;
        bench.disconnect().await;

        let mut bench = bench.back(back).await;
        bench.send("c").await;
        let view = bench.caught_up().await;
        assert_eq!(view.waiting, Some(Waiting::Handoff));
        assert_eq!(shown(&view), [("b", PromptState::Uncertain), ("c", PromptState::Pending)]);

        bench.chat.stop(StoppedBy::Person).await.unwrap();
        assert_eq!(bench.disposition("b"), withdrawn(Attempt::Unknown));
        bench.told_to_stop().await;
        bench.exits(false);
        bench.fails("b", unconfirmed());
        bench.runs(Execution::without_an_agent());
        bench.report(WorkerEvent::Stopped);
        bench.settled().await;
        assert_eq!(bench.disposition("b"), withdrawn(Attempt::Failed(unconfirmed())));
        bench.disconnect().await;
        bench.connect().await;
        bench.send_to_worker("d").await;
        assert_eq!(bench.log_of_b(), ["b sent", "b unconfirmed"]);
    }
}

#[tokio::test]
async fn a_prompt_withdrawn_offline_stays_withdrawn_when_the_worker_reports_back_or_is_lost() {
    let failure = PromptFailure::Launch("no such program".into());
    for (back, arrives, known) in [
        (Back::Reconnected, false, Attempt::Unknown),
        (Back::Restarted, true, Attempt::Failed(failure.clone())),
        (Back::ToANewWorker, true, Attempt::Failed(never_told())),
        (Back::RestartedToANewWorker, false, Attempt::Failed(never_told())),
    ] {
        let mut bench = Bench::running_a().await;
        if arrives {
            bench.send_to_worker("b").await;
            bench.disconnect().await;
        } else {
            bench.supersede();
            bench.send("b").await;
            bench.lost().await;
        }
        bench.chat.stop(StoppedBy::Person).await.unwrap();
        assert_eq!(bench.disposition("b"), withdrawn(Attempt::Unknown));
        if arrives && !back.loses_the_worker() {
            bench.fails("b", failure.clone());
        }
        let mut bench = bench.back(back).await;
        bench.told_to_stop().await;
        let view = bench.caught_up().await;
        assert_eq!(bench.disposition("b"), withdrawn(known), "{back:?}");
        assert_eq!(view.status, SessionStatus::Stopping(None));
        if back.loses_the_worker() {
            assert_eq!(view.unconfirmed, [Unconfirmed { id: "b".into(), withdrawn: true }]);
            assert_eq!(bench.log_of_b(), ["b sent", "b unconfirmed"]);
        }
        bench.report(WorkerEvent::Stopped);
        bench.settled().await;
        bench.send_to_worker("d").await;
    }
}

#[tokio::test]
async fn stop_goes_again_only_if_the_worker_neither_has_it_nor_has_said_how_it_went_and_ends_an_unanswered_prompt() {
    let failed = WorkerEvent::StopFailed { cause: "a server is still running".into() };
    let still_alive = SessionStatus::Stopping(Some("a server is still running".into()));
    for (back, arrives, outcome, status, waiting) in [
        (Back::Reconnected, false, None, SessionStatus::Stopping(None), None),
        (Back::Restarted, true, None, SessionStatus::Stopping(None), Some(Waiting::StopOutcome)),
        (Back::Reconnected, true, Some(WorkerEvent::Stopped), SessionStatus::Stopped, None),
        (Back::Restarted, true, Some(failed), still_alive, Some(Waiting::StopAgain)),
        (Back::ToANewWorker, true, Some(WorkerEvent::Stopped), SessionStatus::Stopping(None), None),
        (Back::RestartedToANewWorker, true, None, SessionStatus::Stopping(None), None),
    ] {
        let mut bench = Bench::running_a().await;
        bench.send_to_worker("b").await;
        if arrives {
            bench.request_stop().await;
            bench.disconnect().await;
        } else {
            bench.supersede();
            bench.chat.stop(StoppedBy::Person).await.unwrap();
            assert_eq!(bench.lost().await, Lost::Command(Error::Disconnected));
        }
        if let Some(outcome) = outcome {
            bench.report(outcome);
        }

        let mut bench = bench.back(back).await;
        if back.loses_the_worker() || !arrives {
            bench.told_to_stop().await;
        } else {
            let view = bench.caught_up().await;
            assert_eq!((&view.status, view.waiting), (&status, waiting), "{back:?}");
            if waiting == Some(Waiting::StopAgain) {
                bench.request_stop().await;
            }
        }
        if status != SessionStatus::Stopped {
            bench.report(WorkerEvent::Stopped);
        }
        bench.settled().await;
        assert_eq!(bench.view().status, SessionStatus::Stopped, "{back:?}");
        let known = if back.loses_the_worker() { Attempt::Failed(never_told()) } else { Attempt::Unknown };
        assert_eq!(bench.disposition("b"), withdrawn(known), "{back:?}");
        bench.send_to_worker("d").await;
    }
}

#[tokio::test]
async fn what_the_worker_says_it_had_before_a_command_arrived_doesnt_send_that_again() {
    let had_nothing = WorkerEvent::Outstanding { prompt: None, stop: false, control: None };
    let mut bench = Bench::running_a().await;
    bench.send_to_worker("b").await;
    bench.report(had_nothing.clone());
    bench.settled().await;
    let view = bench.view();
    assert_eq!((view.waiting, shown(&view)), (Some(Waiting::Handoff), vec![("b", PromptState::Sending)]));

    bench.request_stop().await;
    bench.report(had_nothing);
    bench.settled().await;
    assert_eq!(bench.view().waiting, Some(Waiting::StopOutcome));
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    bench.send_to_worker("d").await;
}

#[tokio::test]
async fn a_report_of_what_the_worker_runs_sends_nothing_until_it_says_what_it_still_has() {
    for stops in [false, true] {
        let mut bench = Bench::running_a().await;
        bench.supersede();
        bench.send("b").await;
        bench.lost().await;
        if stops {
            bench.chat.stop(StoppedBy::Person).await.unwrap();
        }
        bench.worker.say_nothing_of_what_it_has();
        bench.connect().await;
        bench.runs(running());
        bench.settled().await;
        let view = bench.view();
        assert_eq!((view.waiting, view.stale), (Some(Waiting::Replay), true));

        bench.report(WorkerEvent::Outstanding { prompt: None, stop: false, control: None });
        if stops {
            bench.told_to_stop().await;
        } else {
            assert_eq!(bench.delivery().await.id.as_str(), "b");
        }
    }
}
