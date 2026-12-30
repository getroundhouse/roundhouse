//! Which conversation a launch carries on with. Every prompt says, since the agent it was meant for can be gone by the
//! time it gets there.

use protocol::capability::conversation::Start;
use protocol::event::TurnOutcome;
use protocol::model::AgentKind;
use protocol::worker::executions::Intent;
use rrpc::{Error, ProcessingError};

use super::super::{Conversation, Lost, Timing};
use super::bench::{Bench, another_agent, on, opened, run, running, starting};
use crate::store::scheduling::tests::refuse_writes;

/// With what the agent is given should it no longer have the conversation.
fn resume(bench: &Bench, conversation: &str, prompts: &[&str]) -> Start {
    Start::Resume { conversation: conversation.into(), history: bench.history(prompts) }
}

fn conversation(agent: AgentKind, id: &str) -> Conversation {
    Conversation { agent, id: Some(id.into()), opened: true }
}

#[tokio::test]
async fn every_prompt_carries_the_conversation_that_was_opened_whatever_has_been_replaced_since() {
    let mut bench = Bench::new().await;
    bench.send("a").await;
    let chosen_by_the_hub = Start::New { conversation: Some("s".into()) };
    assert_eq!(bench.start_of("a").await, chosen_by_the_hub, "nothing has opened it");
    bench.runs(starting());
    bench.opens(1, "chosen");
    bench.runs(running());
    bench.accepts("a");

    bench.send("b").await;
    let steer = bench.delivery().await;
    assert_eq!((steer.intent, steer.opening.start), (Intent::Immediate, resume(&bench, "chosen", &["a"])));
    bench.accepts("b");
    bench.turn_ends(TurnOutcome::Success);
    bench.agent_goes(1);
    bench.settled().await;

    let mut bench = bench.restart_the_hub().await;
    bench.connect().await;
    bench.send("c").await;
    assert_eq!(bench.start_of("c").await, resume(&bench, "chosen", &["a", "b"]), "after a new hub");
    bench.lose_the_worker().await;
    bench.send("d").await;
    assert_eq!(bench.start_of("d").await, resume(&bench, "chosen", &["a", "b"]), "after a new worker");
}

#[tokio::test]
async fn only_the_run_the_chat_is_on_says_which_conversation_the_chat_has() {
    let mut bench = Bench::running_a().await;
    let claude = run().selection;
    let is = |id| conversation(AgentKind::Claude, id);
    bench.opens(1, "first");
    bench.settled().await;
    assert_eq!(bench.saved().conversation, is("first"));

    bench.agent_goes(1);
    bench.runs(on(2, &claude, starting()));
    bench.opens(2, "second");
    bench.settled().await;
    let shown = bench.store.chat(&"s".into()).unwrap().rev;
    for (run, said) in [(1, "first"), (2, "second"), (1, "another")] {
        bench.report(opened(run, said, run == 1));
        bench.settled().await;
        assert_eq!(bench.saved().conversation, is("second"), "run {run} said {said}");
    }
    assert_eq!(bench.store.chat(&"s".into()).unwrap().rev, shown, "clients have nothing new to read");

    // As one that carries out an approved plan afresh does.
    bench.opens(2, "third");
    bench.settled().await;
    assert_eq!(bench.saved().conversation, is("third"));
    bench.agent_goes(2);
    bench.settled().await;
    bench.send("b").await;
    assert_eq!(
        bench.start_of("b").await,
        resume(&bench, "third", &["a"]),
        "a replacement the old run opened isn't the chat's"
    );
}

#[tokio::test]
async fn a_conversation_is_saved_with_the_cursor_past_it() {
    let mut bench = Bench::running_a().await;
    let before = bench.saved();
    refuse_writes(&bench.store, true);
    bench.opens(1, "first");
    let lost = bench.lost().await;
    assert!(matches!(lost, Lost::Events(ProcessingError::Handler { cause: Error::Internal, .. })), "{lost:?}");
    assert_eq!(bench.saved(), before);

    refuse_writes(&bench.store, false);
    bench.connect().await;
    bench.caught_up().await;
    let first = bench.saved();
    assert_eq!(first.conversation, conversation(AgentKind::Claude, "first"));
    let position = before.cursor.unwrap().through + 1;
    assert_eq!(first.cursor.unwrap().through, position + 1, "the worker then said what it still had");
}

#[tokio::test]
async fn a_conversation_that_replaced_a_lost_one_is_given_the_history_again_until_it_takes_a_prompt() {
    for selection in [run().selection, another_agent()] {
        let agent = selection.agent;
        let mut bench = Bench::new().await;
        bench.submit_with(selection.clone(), "a", Timing::Now).await;
        bench.prepared("a").await;
        assert!(matches!(bench.start_of("a").await, Start::New { .. }), "there's no history to give it");
        bench.takes(1, &selection, "a", "lost").await;
        bench.agent_goes(1);
        bench.settled().await;

        bench.send("b").await;
        assert_eq!(bench.start_of("b").await, resume(&bench, "lost", &["a"]));
        bench.runs(on(2, &selection, starting()));
        bench.report(opened(2, "replacement", true));
        bench.settled().await;
        assert_eq!(bench.saved().conversation, conversation(agent, "replacement"));
        bench.lose_the_worker().await;
        bench.send("c").await;
        let Start::Handoff { conversation: id, history: given } = bench.start_of("c").await else {
            panic!("the replacement may be empty")
        };
        assert_eq!(given, bench.history(&["a"]), "nobody can say whether it was given b");
        assert_eq!(id.is_some(), agent == AgentKind::Claude, "only Claude's are the hub's to name");
        assert!(["s", "lost", "replacement"].iter().all(|used| id.as_ref().is_none_or(|id| id.as_str() != *used)));

        bench.runs(on(3, &selection, starting()));
        bench.opens(3, "third");
        bench.runs(on(3, &selection, running()));
        bench.accepts_on(3, "c");
        bench.settled().await;
        bench.send("d").await;
        assert_eq!(bench.start_of("d").await, resume(&bench, "third", &["a", "c"]));
    }
}
