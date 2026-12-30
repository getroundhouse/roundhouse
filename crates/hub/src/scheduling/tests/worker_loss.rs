//! The worker is lost with whatever it hadn't told the hub, and another takes its place. The hub may have started again
//! too.

use protocol::model::RunId;
use protocol::worker::executions::{PromptFailure, WorkerEvent};
use rrpc::{Error, ProcessingError};

use super::super::{Disposition, Ending, Failure, Lost, PromptState, ScheduleControl, Timing};
use super::bench::{Bench, busy, pending, queued, submission};
use super::reconciling::Back;
use crate::store::scheduling::tests::{refuse_handoffs, refuse_to_settle};

const TO_A_NEW_WORKER: [Back; 2] = [Back::ToANewWorker, Back::RestartedToANewWorker];

pub(super) fn never_told() -> PromptFailure {
    PromptFailure::Unconfirmed("the worker was lost before it said whether the agent took the prompt".into())
}

fn unconfirmed() -> Disposition {
    Disposition::Ended { how: Ending::Failed(never_told()) }
}

fn exits(bench: &Bench) -> Vec<String> {
    bench.log().into_iter().filter(|line| line.starts_with("agent exited")).collect()
}

#[tokio::test]
async fn a_replacement_gets_the_offline_prompt_but_never_the_one_that_was_on_its_way() {
    for back in TO_A_NEW_WORKER {
        let mut bench = Bench::running_a().await;
        bench.send_to_worker("b").await;
        bench.disconnect().await;
        bench.send("d").await;
        bench.queue("e").await;

        let mut bench = bench.back(back).await;
        assert_eq!(bench.delivery().await.id.as_str(), "d");
        bench.settled().await;
        assert_eq!(bench.disposition("b"), unconfirmed());
        assert_eq!(bench.saved_queue(), [pending("d"), queued("e")]);
        assert_eq!(bench.log_of_b(), ["b sent", "b unconfirmed"]);
        assert_eq!(bench.saved().control, ScheduleControl::Failed { why: Failure::Interrupted });
    }
}

#[tokio::test]
async fn an_outcome_counts_if_the_hub_recorded_it_before_the_worker_was_lost() {
    let accepted = WorkerEvent::PromptAccepted { prompt: "b".into(), run: RunId::new(1) };
    let blocked = WorkerEvent::PromptBlocked { prompt: "b".into() };
    let no = PromptFailure::Rejected("no".into());
    let rejected = WorkerEvent::PromptFailed { prompt: "b".into(), failure: no.clone() };
    let ended = |failure| Disposition::Ended { how: Ending::Failed(failure) };
    for (outcome, recorded, disposition, next, log) in [
        (accepted.clone(), true, Disposition::Delivered, "d", &["b sent", "b taken"][..]),
        (rejected, true, ended(no), "d", &["b sent", "b dropped"]),
        (blocked, true, Disposition::Pending, "b", &["b sent"]),
        (accepted, false, unconfirmed(), "d", &["b sent", "b unconfirmed"]),
    ] {
        let mut bench = Bench::running_a().await;
        bench.send_to_worker("b").await;
        bench.send("d").await;
        bench.runs(busy());
        bench.settled().await;
        if recorded {
            bench.report(outcome);
            bench.settled().await;
            bench.disconnect().await;
        } else {
            bench.disconnect().await;
            bench.report(outcome);
        }

        let mut bench = bench.back(Back::RestartedToANewWorker).await;
        assert_eq!(bench.delivery().await.id.as_str(), next);
        bench.settled().await;
        assert_eq!(bench.disposition("b"), disposition);
        assert_eq!(bench.log_of_b(), log);
        assert_eq!(bench.saved().control, ScheduleControl::Failed { why: Failure::Interrupted });
        assert_eq!(exits(&bench), ["agent exited: WorkerLost"]);
    }
}

#[tokio::test]
async fn losing_the_worker_after_exit_and_before_idle_doesnt_end_the_run_twice() {
    let mut bench = Bench::running_a().await;
    bench.turn_ends(protocol::event::TurnOutcome::Success);
    bench.exits(false);
    bench.settled().await;
    assert!(bench.saved().run().is_none());
    assert_eq!(exits(&bench), ["agent exited: Unexpected"]);
    bench.disconnect().await;

    let bench = bench.back(Back::RestartedToANewWorker).await;
    bench.caught_up().await;
    assert_eq!(exits(&bench), ["agent exited: Unexpected"]);
    assert_eq!(bench.saved().control, ScheduleControl::Active);
}

#[tokio::test]
async fn the_next_worker_still_waits_for_the_prompts_files() {
    let mut bench = Bench::running_a().await;
    bench.wait_for_file("b").await;
    bench.disconnect().await;

    let mut bench = bench.back(Back::RestartedToANewWorker).await;
    bench.caught_up().await;
    assert_eq!(bench.saved().handoff, None);
    assert_eq!(bench.saved_queue(), [pending("b")]);
    bench.prepared("b").await;
    assert_eq!(bench.delivery().await.id.as_str(), "b");
}

#[tokio::test]
async fn only_the_same_workers_word_can_make_an_uncertain_prompt_safe_to_resend() {
    for answers in [false, true] {
        let mut bench = Bench::running_a().await;
        bench.supersede();
        bench.send("b").await;
        assert_eq!(bench.lost().await, Lost::Command(Error::Disconnected));
        bench.settled_offline().await;
        assert_eq!(bench.saved().handoff, Some("b".into()));
        assert_eq!(bench.sent(), [("b".into(), PromptState::Uncertain)]);
        if answers {
            bench.runs(busy());
            bench.connect().await;
            bench.caught_up().await;
            assert_eq!(bench.saved().handoff, None);
            assert_eq!(bench.saved().execution, Some(busy()));
            bench.disconnect().await;
        }
        bench.send("d").await;
        let mut bench = bench.back(Back::RestartedToANewWorker).await;
        assert_eq!(bench.delivery().await.id.as_str(), if answers { "b" } else { "d" });
        bench.caught_up().await;
        assert_eq!(bench.disposition("b"), if answers { Disposition::Pending } else { unconfirmed() });
    }
}

#[tokio::test]
async fn a_prompt_the_connection_refuses_was_never_sent_so_the_next_worker_is_offered_it() {
    for back in TO_A_NEW_WORKER {
        let mut bench = Bench::running_a().await;
        let mut too_long = submission("b", Timing::Now);
        too_long.prompt.text = "b".repeat(rrpc_runtime::Limits::default().frame_bytes);
        bench.chat.submit(too_long).await.unwrap();
        assert_eq!(bench.lost().await, Lost::Command(Error::TooLarge));

        let mut bench = bench.back(back).await;
        assert_eq!(bench.lost().await, Lost::Command(Error::TooLarge), "{back:?}");
        bench.settled_offline().await;
        assert_eq!(bench.saved().handoff, None, "{back:?}");
        assert_eq!(bench.saved_queue(), [pending("b")], "{back:?}");
        assert_eq!(bench.sent(), [("b".into(), PromptState::Pending)], "{back:?}");
    }
}

#[tokio::test]
async fn a_loss_the_hub_couldnt_save_is_recorded_once_when_it_can() {
    let mut bench = Bench::running_a().await;
    bench.send_to_worker("b").await;
    let (before, log) = (bench.saved(), bench.log());
    refuse_to_settle(&bench.store, true);
    bench.disconnect().await;
    let mut bench = bench.back(Back::ToANewWorker).await;
    let lost = bench.lost().await;
    assert!(matches!(lost, Lost::Events(ProcessingError::Handler { cause: Error::Internal, .. })), "{lost:?}");
    assert_eq!((bench.saved(), bench.log()), (before, log));

    refuse_to_settle(&bench.store, false);
    bench.connect().await;
    bench.caught_up().await;
    bench.lose_the_worker().await;
    bench.caught_up().await;
    assert_eq!(bench.disposition("b"), unconfirmed());
    assert_eq!(bench.log(), ["a sent", "a taken", "b sent", "b unconfirmed", "agent exited: WorkerLost"]);
}

#[tokio::test]
async fn losing_a_worker_before_launch_only_costs_the_prompt_whose_handoff_was_saved() {
    let mut bench = Bench::new().await;
    refuse_handoffs(&bench.store, true);
    bench.send("a").await;
    assert_eq!(bench.lost().await, Lost::Storage);
    assert_eq!(bench.saved().handoff, None);

    refuse_handoffs(&bench.store, false);
    let mut bench = bench.back(Back::RestartedToANewWorker).await;
    assert_eq!(bench.delivery().await.id.as_str(), "a");
    assert_eq!(bench.saved().handoff, Some("a".into()));
    bench.queue("d").await;
    bench.lose_the_worker().await;
    assert_eq!(bench.delivery().await.id.as_str(), "d");
    assert_eq!(bench.disposition("a"), unconfirmed());
    assert!(exits(&bench).is_empty());
}
