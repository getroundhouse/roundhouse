//! What an agent new to the chat would be given of it.

use protocol::capability::conversation::HistoryItem;
use protocol::event::TurnOutcome;
use protocol::model::{RunId, Seq, StoppedBy};
use protocol::worker::executions::{PromptFailure, TurnEnd, TurnId, WorkerEvent};

use super::super::{Attempt, ScheduleControl, Timing};
use super::bench::{Bench, busy, running_turn, turn_end, withdrawn};
use super::unconfirmed::unconfirmed;

/// As of `through`, or now.
fn history(bench: &Bench, through: Option<Seq>) -> Vec<String> {
    let items = bench.store.history_through(&"s".into(), through).unwrap().into_iter();
    let words = items.map(|item| match item {
        HistoryItem::User { text } => {
            let (reference, words) = text.split_once('\n').unwrap();
            let id = words.strip_prefix("do ").unwrap();
            let seq = bench.store.submitted(&"s".into(), &id.into()).unwrap().unwrap().at.unwrap();
            assert_eq!(reference, format!("[prompt {}]", seq.get()));
            words.to_owned()
        }
        HistoryItem::Assistant { text } => text,
        HistoryItem::Tool { name, .. } => panic!("no agent here uses {name}"),
    });
    words.collect()
}

fn newest(bench: &Bench) -> Seq {
    bench.store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap().last().unwrap().seq
}

async fn restart_at(mut bench: Bench, restart: usize, step: usize) -> Bench {
    bench.settled().await;
    if restart == step {
        bench = bench.restart_the_hub().await;
        bench.connect().await;
        bench.settled().await;
    }
    bench
}

#[tokio::test]
async fn a_late_intake_survives_restart_without_claiming_the_next_turn() {
    for stop in [false, true] {
        for restart in 0..=5 {
            let mut bench = Bench::running_a().await;
            let mut p = super::bench::submission("p", Timing::Now);
            p.device = Some("studio".into());
            let logged = bench.chat.submit(p).await.unwrap().at.unwrap();
            bench.start_of("p").await;
            let sent = newest(&bench);
            let bench = restart_at(bench, restart, 0).await;
            let bench = restart_at(bench, restart, 1).await;
            let end = TurnEnd { result: Some("First reply".into()), ..turn_end(TurnOutcome::Success, vec![]) };
            bench.report(WorkerEvent::TurnEnded { turn: TurnId { run: RunId::new(1), number: 1 }, end: Box::new(end) });
            let bench = restart_at(bench, restart, 2).await;
            bench.runs(running_turn(2));
            let mut bench = restart_at(bench, restart, 3).await;
            assert_eq!(bench.saved().turn(), running_turn(2).turn());
            let started = bench.store.last_turn_started(&"s".into()).unwrap().unwrap();
            if stop {
                bench.request_stop().await;
            } else {
                let ask = protocol::fixtures::approval_request("worker", protocol::fixtures::to_run("ls"));
                bench.says(ask.into());
            }
            let bench = restart_at(bench, restart, 4).await;
            let before = bench.saved();
            assert_eq!(before.undecided.len(), usize::from(!stop));
            let contents = |bench: &Bench| bench.store.scheduled_prompt(&"s".into(), &"p".into()).unwrap().has_contents;
            assert!(contents(&bench));
            let before_intake = newest(&bench);
            bench.accepts("p");
            let mut bench = restart_at(bench, restart, 5).await;
            bench.accepts("p");
            bench.settled().await;
            assert!(!contents(&bench));
            let after = bench.saved();
            assert_eq!(bench.store.prompt_device(&"s".into(), logged).unwrap(), Some("studio".into()));
            assert_eq!(after.execution, before.execution);
            assert_eq!(after.undecided, before.undecided);
            assert_eq!(after.control, before.control);
            assert_eq!(bench.store.last_turn_started(&"s".into()).unwrap(), Some(started));
            assert_eq!(history(&bench, Some(sent)), ["do a"]);
            assert_eq!(history(&bench, Some(before_intake)), ["do a", "First reply"]);
            assert_eq!(history(&bench, None), ["do a", "First reply", "do p"]);
            assert!(after.handoff.is_none() && after.queue.is_empty());
            if stop {
                assert_eq!(bench.disposition("p"), withdrawn(Attempt::Accepted));
                bench.report(WorkerEvent::Stopped);
                bench.settled().await;
            }
            bench.send_to_worker("next").await;
        }
    }
}

#[tokio::test]
async fn a_prompt_is_in_the_history_from_where_the_agent_took_it() {
    let mut bench = Bench::running_a().await;
    bench.send("b").await;
    bench.delivery().await;
    let sent = newest(&bench);
    assert_eq!(history(&bench, None), ["do a"]);

    let end = TurnEnd { result: Some("Did a".into()), ..turn_end(TurnOutcome::Success, vec![]) };
    bench.report(WorkerEvent::TurnEnded { turn: TurnId { run: RunId::new(1), number: 1 }, end: Box::new(end) });
    bench.settled().await;
    let ended = newest(&bench);
    assert_eq!(history(&bench, None), ["do a", "Did a"]);

    bench.accepts("b");
    bench.settled().await;
    assert_eq!(history(&bench, Some(sent)), ["do a"]);
    assert_eq!(history(&bench, Some(ended)), ["do a", "Did a"]);
    assert_eq!(history(&bench, None), ["do a", "Did a", "do b"]);
    assert_eq!(bench.log(), ["a sent", "a taken", "b sent", "turn ended: Success", "b taken"]);
}

#[tokio::test]
async fn a_prompt_the_agent_isnt_known_to_have_taken_is_only_in_the_chats_log() {
    let rejected = PromptFailure::Rejected("no".into());
    for (failure, why) in [(rejected, &["b dropped", "no"][..]), (unconfirmed(), &["b unconfirmed"])] {
        let mut bench = Bench::running_a().await;
        bench.send("b").await;
        bench.delivery().await;
        let sent = newest(&bench);
        bench.fails("b", failure);
        bench.settled().await;
        assert_eq!(history(&bench, Some(sent)), ["do a"]);
        assert_eq!(history(&bench, None), ["do a"]);

        bench.runs(busy());
        bench.settled().await;
        bench.send("c").await;
        bench.queue("d").await;
        assert_eq!(history(&bench, None), ["do a"]);
        bench.chat.stop(StoppedBy::Person).await.unwrap();
        assert_eq!(history(&bench, None), ["do a"]);
        let log = ["a sent", "a taken", "b sent"].iter().chain(why).chain(&["c sent", "c dropped"]);
        assert_eq!(bench.log(), log.copied().collect::<Vec<_>>());
    }
}

#[tokio::test]
async fn a_prompt_withdrawn_on_its_way_is_in_the_history_only_if_the_agent_turns_out_to_have_taken_it() {
    let accepted = WorkerEvent::PromptAccepted { prompt: "b".into(), run: RunId::new(1) };
    let failed = |failure| WorkerEvent::PromptFailed { prompt: "b".into(), failure };
    let blocked = WorkerEvent::PromptBlocked { prompt: "b".into() };
    let no = PromptFailure::Rejected("no".into());
    for (outcomes, known, logged, given) in [
        (vec![], Attempt::Unknown, None, &["do a"][..]),
        (vec![blocked], Attempt::NotDelivered, Some("b dropped"), &["do a"]),
        (vec![failed(no.clone())], Attempt::Failed(no), Some("b dropped"), &["do a"]),
        (vec![failed(unconfirmed())], Attempt::Failed(unconfirmed()), None, &["do a"]),
        (vec![accepted.clone(), accepted], Attempt::Accepted, Some("b taken"), &["do a", "do b"]),
    ] {
        let mut bench = Bench::running_a().await;
        bench.send("b").await;
        bench.delivery().await;
        let sent = newest(&bench);
        bench.request_stop().await;
        assert_eq!(bench.disposition("b"), withdrawn(Attempt::Unknown));
        assert_eq!(history(&bench, None), ["do a"]);

        for outcome in outcomes {
            bench.report(outcome);
        }
        bench.report(WorkerEvent::Stopped);
        bench.settled().await;
        assert_eq!(history(&bench, Some(sent)), ["do a"]);
        assert_eq!(history(&bench, None), given);
        assert_eq!(bench.log_of_b(), ["b sent", "b unconfirmed"].into_iter().chain(logged).collect::<Vec<_>>());
        assert_eq!(bench.disposition("b"), withdrawn(known));
        assert!(bench.saved_queue().is_empty());
        assert_eq!(bench.saved().control, ScheduleControl::Stopped);
        bench.send_to_worker("d").await;
    }
}
