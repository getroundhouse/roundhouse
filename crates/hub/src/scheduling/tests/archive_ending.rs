//! A request to archive once a turn succeeds ends with that turn, however it ends.

use protocol::event::TurnOutcome;
use protocol::model::{RunId, StoppedBy, WorkspaceStatus};
use protocol::worker::executions::{Execution, RunExit, TurnEnd, TurnId, WorkerEvent};
use rrpc::Event;

use super::super::Timing;
use super::archiving::{ANOTHER_WORKER, succeeded, success};
use super::bench::{Bench, idle, running, running_turn, turn_end};
use crate::store::{ArchiveAfterTurn, Report, Schedule, StoreError};

/// `false` if the hub couldn't save it.
type Ends = fn(&Bench) -> bool;

/// Each way the turn that asked ends without a reply.
const WITHOUT_A_REPLY: [(&str, Ends); 9] = [
    ("idle without a result", |bench| bench.hears("s", runs(idle()))),
    ("stopped", |bench| bench.store.stop_chat(&mut Schedule::new("s".into()), StoppedBy::Person, true).is_ok()),
    ("failed", |bench| bench.hears("s", ended(1, TurnOutcome::Error))),
    ("cancelled", |bench| bench.hears("s", ended(1, TurnOutcome::Cancelled))),
    ("unknown", |bench| bench.hears("s", ended(1, TurnOutcome::Unknown))),
    ("only compacted", |bench| bench.hears("s", succeeded(TurnEnd { only_compacted: true, ..success() }))),
    ("request failed", |bench| bench.hears("s", succeeded(TurnEnd { request_failed: true, ..success() }))),
    ("exited", |bench| bench.hears("s", exited(1))),
    ("worker lost", |bench| {
        let gone = bench.next("s", runs(Execution::without_an_agent()));
        bench.records("s", &Event { source: ANOTHER_WORKER, position: 1, ..gone }).is_some()
    }),
];

fn runs(execution: Execution) -> WorkerEvent {
    WorkerEvent::ExecutionChanged(Box::new(execution))
}

fn ended(run: u64, outcome: TurnOutcome) -> WorkerEvent {
    WorkerEvent::TurnEnded {
        turn: TurnId { run: RunId::new(run), number: 1 },
        end: Box::new(turn_end(outcome, vec![])),
    }
}

fn exited(run: u64) -> WorkerEvent {
    WorkerEvent::RunExited { run: RunId::new(run), requested: false, during_a_turn: true, exit: RunExit::default() }
}

impl Bench {
    fn hears(&self, chat: &str, value: WorkerEvent) -> bool {
        self.records(chat, &self.next(chat, value)).is_some()
    }
}

#[tokio::test]
async fn a_turn_that_ends_without_a_reply_cancels_the_archive_for_every_later_one() {
    for (how, ends) in WITHOUT_A_REPLY {
        let bench = Bench::beside_other_chats().await;
        bench.asks_to_archive().unwrap();
        assert!(ends(&bench), "{how}");

        for later in [runs(idle()), runs(running_turn(2))] {
            assert!(bench.hears("s", later), "{how}");
        }
        assert!(bench.succeeds_on(2).is_none(), "{how}");
        assert_eq!(bench.workspace(), WorkspaceStatus::Ready, "{how}");
    }
}

#[tokio::test]
async fn the_end_of_the_turn_and_the_cancellation_are_saved_together_or_not_at_all() {
    for write in ["DELETE ON archives_after_turn", "INSERT ON scheduled_sessions"] {
        for (how, ends) in WITHOUT_A_REPLY {
            let bench = Bench::beside_other_chats().await;
            bench.asks_to_archive().unwrap();
            let kept = || (bench.saved(), bench.store.diagnostic_chat("s".into()).unwrap().last_seq);
            let before = kept();
            let refuse = format!("CREATE TRIGGER refused BEFORE {write} BEGIN SELECT RAISE(ABORT, 'no'); END");
            bench.store.holding_writes().execute_batch(&refuse).unwrap();
            assert!(!ends(&bench), "{how}, {write}");
            bench.store.holding_writes().execute_batch("DROP TRIGGER refused").unwrap();

            assert_eq!(kept(), before, "{how}, {write}");
            assert!(matches!(bench.succeeds(), Some(ArchiveAfterTurn::Claimed(_))), "{how}, {write}");
        }
    }
}

#[tokio::test]
async fn what_happened_to_another_turn_run_or_chat_leaves_the_archive_to_happen() {
    let bench = Bench::beside_other_chats().await;
    let earlier = bench.next("s", ended(1, TurnOutcome::Error));
    assert_eq!(bench.records("s", &earlier), Some((Report::Recorded, None)));
    bench.submits("s", "b", Timing::Now).unwrap();
    let accepted = WorkerEvent::PromptAccepted { prompt: "b".into(), run: RunId::new(1) };
    for starts in [runs(idle()), runs(running_turn(2)), accepted] {
        assert!(bench.hears("s", starts));
    }
    bench.archive_after(2).unwrap();

    assert_eq!(bench.records("s", &earlier), Some((Report::Repeated, None)));
    let compacted = TurnEnd { only_compacted: true, ..success() };
    let compacted = WorkerEvent::TurnEnded { turn: TurnId { run: RunId::new(7), number: 1 }, end: Box::new(compacted) };
    for stale in [ended(7, TurnOutcome::Error), compacted, exited(7)] {
        assert!(bench.hears("s", stale));
    }
    for elsewhere in [runs(running()), ended(1, TurnOutcome::Error), runs(idle())] {
        assert!(bench.hears("t", elsewhere));
    }
    bench.store.stop_chat(&mut Schedule::new("t".into()), StoppedBy::Person, false).unwrap();

    assert!(matches!(bench.succeeds_on(2), Some(ArchiveAfterTurn::Claimed(_))));
}

#[tokio::test]
async fn a_result_closes_the_window_to_request_archive_before_idle() {
    let bench = Bench::beside_other_chats().await;
    assert!(bench.hears("s", ended(1, TurnOutcome::Success)));
    assert!(matches!(bench.asks_to_archive(), Err(StoreError::ArchiveBlocked(_))));
    assert!(bench.hears("s", runs(running_turn(2))));
    assert!(bench.succeeds_on(2).is_none());
    assert_eq!(bench.workspace(), WorkspaceStatus::Ready);
}
