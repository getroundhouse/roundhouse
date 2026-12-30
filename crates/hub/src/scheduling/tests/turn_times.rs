use protocol::event::{EventBody, TurnOutcome};
use protocol::model::Seq;
use protocol::worker::executions::{Execution, Foreground, WorkerEvent};

use super::bench::{Bench, idle, running, turn_end};

#[tokio::test]
async fn each_turn_ends_saying_when_it_started_and_the_record_says_when_the_newest_did() {
    let mut bench = Bench::running_a().await;
    let started = |bench: &Bench| bench.store.last_turn_started(&"s".into()).unwrap();
    let first = started(&bench);
    assert!(first.is_some());
    assert!(bench.controls().delivery.steering.is_some());
    bench.turn_ends(TurnOutcome::Success);
    bench.settled().await;
    assert!(bench.controls().delivery.steering.is_none());
    bench.send("b").await;
    bench.settled().await;
    assert_eq!(bench.controls().delivery.waiting, Some(super::super::Waiting::Input));
    waiting::task::wait("the hub's clock to move on", || Some(crate::store::now_ms()) > first).await;

    // An autonomous turn can look just like the previous one, with no idle report in between.
    bench.runs(Execution { foreground: Foreground::Running { turn: 2 }, ..running() });
    bench.start_of("b").await;
    bench.accepts("b");
    bench.settled().await;
    let second = started(&bench);
    assert!(second > first, "{second:?} {first:?}");
    waiting::task::wait("the hub's clock to move on", || Some(crate::store::now_ms()) > second).await;
    let foreground = Foreground::WaitingApproval { turn: 2 };
    bench.runs(Execution { foreground, ..running() });
    bench.turn_ends_on(1, 2, TurnOutcome::Success);
    bench.runs(idle());
    bench.settled().await;

    assert_eq!(started(&bench), second, "asking for approval is part of the turn");
    let events = bench.store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap();
    let ended = events.iter().filter_map(|event| {
        let EventBody::TurnEnded { started_at_ms, .. } = event.body else { return None };
        Some(started_at_ms)
    });
    assert_eq!(ended.collect::<Vec<_>>(), [first, second]);
}

#[tokio::test]
async fn a_failed_stop_preserves_the_open_turn_and_its_start_time() {
    let mut bench = Bench::running_a().await;
    let at = bench.store.last_turn_started(&"s".into()).unwrap().unwrap();
    waiting::task::wait("the hub's clock to move on", || crate::store::now_ms() > at).await;
    bench.request_stop().await;
    let foreground = Foreground::Terminating { turn: Some(1) };
    bench.runs(Execution { foreground, ..super::bench::busy() });
    bench.settled().await;
    assert!(bench.controls().delivery.steering.is_none());
    assert_eq!(bench.saved().turn(), running().turn());

    bench.runs(running());
    bench.report(WorkerEvent::StopFailed { cause: "still running".into() });
    bench.settled().await;
    assert_eq!(bench.store.last_turn_started(&"s".into()).unwrap(), Some(at));
}

#[tokio::test]
async fn a_late_result_cannot_end_another_turn_of_the_same_run() {
    let bench = Bench::running_a().await;
    let first = bench.saved().turn().unwrap();
    bench.turn_ends(TurnOutcome::Success);
    bench.runs(Execution { foreground: Foreground::Running { turn: 2 }, ..running() });
    bench.settled().await;
    let second = bench.saved().turn().unwrap();
    let log = bench.log();
    let late = turn_end(TurnOutcome::Error, vec!["too late".into()]);
    bench.report(WorkerEvent::TurnEnded { turn: first, end: Box::new(late) });
    bench.settled().await;

    assert_eq!(bench.log(), log);
    assert_ne!(first, second);
    assert_eq!(bench.saved().turn(), Some(second));
    assert!(bench.controls().delivery.steering.is_some());
    assert!(bench.controls().delivery.suspended.is_none());
}
