use protocol::event::EventBody;
use protocol::model::Seq;
use protocol::worker::sessions::{Execution, Foreground};

use super::bench::{Bench, running};

#[tokio::test]
async fn each_turn_ends_saying_when_it_started_and_the_record_says_when_the_newest_did() {
    let mut bench = Bench::running_a().await;
    let started = |bench: &Bench| bench.store.get_session(&"s".into()).unwrap().session.turn_started_at_ms;
    let first = started(&bench);
    assert!(first.is_some());
    bench.ends_its_turn();
    bench.settled().await;
    waiting::task::wait("the hub's clock to move on", || Some(crate::store::now_ms()) > first).await;

    bench.send_to_worker("b").await;
    bench.runs(running());
    bench.accepts("b");
    bench.settled().await;
    let second = started(&bench);
    assert!(second > first, "{second:?} {first:?}");
    waiting::task::wait("the hub's clock to move on", || Some(crate::store::now_ms()) > second).await;
    let foreground = Foreground::WaitingApproval { turn: None };
    bench.runs(Execution { foreground, ..running() });
    bench.ends_its_turn();
    bench.settled().await;

    assert_eq!(started(&bench), second, "asking for approval is part of the turn");
    let events = bench.store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap();
    let ended = events.iter().filter_map(|event| {
        let EventBody::TurnEnded { started_at_ms, .. } = event.body else { return None };
        Some(started_at_ms)
    });
    assert_eq!(ended.collect::<Vec<_>>(), [first, second]);
}
