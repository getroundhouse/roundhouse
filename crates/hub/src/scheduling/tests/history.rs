//! What an agent new to the chat would be given of it.

use protocol::capability::conversation::HistoryItem;
use protocol::event::TurnOutcome;
use protocol::model::{RunId, Seq, StoppedBy};
use protocol::worker::sessions::{PromptFailure, TurnEnd, WorkerEvent};

use super::super::{Attempt, SessionControl, Unconfirmed};
use super::bench::{Bench, busy, turn_end, withdrawn};
use super::unconfirmed::unconfirmed;

/// As of `through`, or now.
fn history(bench: &Bench, through: Option<Seq>) -> Vec<String> {
    let items = bench.store.history_through(&"s".into(), through).unwrap().into_iter();
    let words = items.map(|item| match item {
        HistoryItem::User { text } | HistoryItem::Assistant { text } => text,
        HistoryItem::Tool { name, .. } => panic!("no agent here uses {name}"),
    });
    words.collect()
}

fn newest(bench: &Bench) -> Seq {
    bench.store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap().last().unwrap().seq
}

#[tokio::test]
async fn a_prompt_is_in_the_history_from_where_the_agent_took_it() {
    let mut bench = Bench::running_a().await;
    bench.send("b").await;
    bench.delivery().await;
    let sent = newest(&bench);
    assert_eq!(history(&bench, None), ["do a"]);

    let end = TurnEnd { result: Some("Did a".into()), ..turn_end(TurnOutcome::Success, vec![]) };
    bench.report(WorkerEvent::TurnEnded { run: RunId::new(1), turn: None, end: Box::new(end) });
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
    let accepted = WorkerEvent::PromptAccepted { prompt: "b".into(), run: RunId::new(1), turn: None };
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
        let uncertain = known == Attempt::Failed(unconfirmed());
        assert_eq!(bench.disposition("b"), withdrawn(known));
        if uncertain {
            assert_eq!(bench.view().unconfirmed, [Unconfirmed { id: "b".into(), withdrawn: true }]);
        } else {
            assert!(bench.view().unconfirmed.is_empty());
        }
        assert!(bench.saved_queue().is_empty());
        assert_eq!(bench.saved().control, SessionControl::Stopped);
        bench.send_to_worker("d").await;
    }
}
