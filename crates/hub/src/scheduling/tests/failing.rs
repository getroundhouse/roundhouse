use protocol::capability::turns::GoalStatus;
use protocol::event::{EventBody, TokenUsage, TurnOutcome};
use protocol::model::{ModelName, RunId, Seq, StoppedBy};
use protocol::worker::sessions::{AgentRun, Execution, Intent, PromptFailure, TurnEnd, WorkerEvent};

use super::super::{Disposition, Ending, Failure, PromptState, SessionControl, SessionStatus, Waiting};
use super::bench::{
    Bench, busy, idle, pending, promoted, queued, run, running, shown, starting, still_queued, turn_end,
};

#[tokio::test]
async fn after_a_failed_turn_a_blocked_prompt_still_goes_and_the_queue_waits_for_a_fresh_one() {
    let mut bench = Bench::running_a().await;
    bench.queue("c").await;
    bench.send("b").await;
    assert_eq!(bench.delivery().await.id.as_str(), "b", "it steers past what's queued");
    bench.runs(busy());
    bench.blocks("b");
    bench.settled().await;
    assert_eq!(bench.saved_queue(), [queued("c"), pending("b")]);
    assert_eq!(bench.view().waiting, Some(Waiting::Input));

    bench.turn_ends(TurnOutcome::Error);
    bench.settled().await;
    let failed = Failure::Turn { errors: vec!["usage limit".into()] };
    assert_eq!(bench.saved().control, SessionControl::Failed { why: failed.clone() });
    assert_eq!(bench.disposition("a"), Disposition::Delivered);
    assert_eq!(bench.saved_queue(), [queued("c"), pending("b")]);

    bench.runs(idle());
    assert_eq!(bench.delivery().await.id.as_str(), "b");
    bench.runs(running());
    bench.accepts("b");
    bench.ends_its_turn();
    bench.settled().await;
    assert_eq!(bench.saved_queue(), [queued("c")]);
    assert_eq!(still_queued(&bench.view()), ["c"]);
    let view = bench.view();
    assert_eq!((view.status, view.waiting, view.suspended), (SessionStatus::Failed, None, Some(failed)));

    bench.send("d").await;
    assert_eq!(bench.delivery().await.id.as_str(), "d", "c never went");
    bench.runs(running());
    bench.accepts("d");
    bench.ends_its_turn();
    assert_eq!(bench.delivery().await.id.as_str(), "c");
    assert_eq!(bench.saved().control, SessionControl::Active);
}

#[tokio::test]
async fn a_failed_launch_ends_its_prompt_and_sends_the_next_one_already_sent() {
    let mut bench = Bench::new().await;
    bench.send("a").await;
    bench.send("b").await;
    bench.queue("c").await;
    assert_eq!(bench.delivery().await.id.as_str(), "a");
    bench.runs(starting());
    bench.settled().await;
    assert_eq!((bench.view().status, bench.view().waiting), (SessionStatus::Starting, Some(Waiting::Handoff)));

    let failure = PromptFailure::Launch("no such program".into());
    bench.fails("a", failure.clone());
    bench.settled().await;
    assert_eq!(bench.view().waiting, Some(Waiting::AgentStarting), "b waits for the worker to say it's over");
    assert_eq!(bench.disposition("a"), Disposition::Ended { how: Ending::Failed(failure) });
    let why = Failure::Launch { cause: "no such program".into() };
    assert_eq!(bench.saved().control, SessionControl::Failed { why });

    bench.runs(Execution::without_an_agent());
    assert_eq!(bench.delivery().await.id.as_str(), "b");
    bench.settled().await;
    assert_eq!(bench.saved_queue(), [pending("b"), queued("c")]);
    assert_eq!(bench.log(), ["a sent", "b sent", "a dropped", "agent exited: StartFailed"]);
}

#[tokio::test]
async fn a_failure_reported_during_stop_is_kept_and_stop_finishes() {
    let mut bench = Bench::running_a().await;
    bench.request_stop().await;
    bench.turn_ends(TurnOutcome::Error);
    bench.settled().await;
    assert_eq!(bench.saved().control, SessionControl::Stopping { failed: None, by: StoppedBy::Person });
    bench.runs(idle());
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    assert_eq!(bench.saved().control, SessionControl::Stopped);
    assert_eq!(bench.log(), ["a sent", "a taken", "turn ended: Error"]);
}

#[tokio::test]
async fn an_exit_during_a_turn_is_saved_as_a_failure_before_the_queue_could_move() {
    let mut bench = Bench::running_a().await;
    bench.queue("c").await;
    bench.exits(true);
    bench.settled().await;
    let failed = SessionControl::Failed { why: Failure::Exit { code: Some(1), signal: None } };
    assert_eq!(bench.saved().control, failed);

    // The worker disappears before reporting idle. The exit already recorded stands.
    bench.lose_the_worker().await;
    bench.caught_up().await;
    assert_eq!(bench.saved().control, failed);
    assert_eq!(bench.saved_queue(), [queued("c")]);
    assert_eq!(bench.log(), ["a sent", "a taken", "agent exited: Unexpected"]);
    bench.send("d").await;
    assert_eq!(bench.delivery().await.id.as_str(), "d", "a didn't go again");
}

#[tokio::test]
async fn an_exit_after_the_turn_isnt_a_failure_and_settles_no_prompt() {
    let mut bench = Bench::running_a().await;
    bench.send_to_worker("b").await;
    bench.settled().await;
    bench.turn_ends(TurnOutcome::Success);
    bench.exits(false);
    bench.runs(Execution::without_an_agent());
    bench.settled().await;
    assert_eq!(bench.saved().control, SessionControl::Active);
    assert_eq!(shown(&bench.view()), [("b", PromptState::Sending)]);
    assert_eq!(bench.log(), ["a sent", "a taken", "b sent", "turn ended: Success", "agent exited: Unexpected"]);
}

#[tokio::test]
async fn a_promoted_prompt_keeps_its_turn_even_if_a_goal_starts_first_or_that_turn_fails() {
    for outcome in [TurnOutcome::Success, TurnOutcome::Error] {
        let mut bench = Bench::running_a().await;
        bench.queue("b").await;
        bench.queue("c").await;
        bench.ends_its_turn();
        bench.next_is("b", Intent::SeparateTurn).await;
        bench.goal_is(1, Some(GoalStatus::Active));
        bench.runs(running());
        bench.blocks("b");
        bench.settled().await;
        assert_eq!(bench.saved_queue(), [promoted("b"), queued("c")]);
        assert_eq!(bench.view().waiting, Some(Waiting::TurnEnd));

        bench.turn_ends(outcome);
        bench.runs(idle());
        bench.next_is("b", Intent::SeparateTurn).await;
        bench.runs(running());
        bench.accepts("b");
        bench.ends_its_turn();
        bench.settled().await;
        assert_eq!(bench.saved_queue(), [queued("c")]);
        let view = bench.view();
        if outcome == TurnOutcome::Error {
            assert_eq!(view.status, SessionStatus::Failed);
        } else {
            assert_eq!(view.waiting, Some(Waiting::Goal));
        }
    }
}

#[tokio::test]
async fn a_late_report_of_an_earlier_run_goes_in_the_history_and_doesnt_fail_the_run_after_it() {
    let bench = Bench::running_a().await;
    let next = AgentRun { id: RunId::new(2), ..run() };
    bench.runs(Execution { run: Some(next), ..running() });
    bench.turn_ends(TurnOutcome::Error);
    bench.exits(true);
    bench.settled().await;
    assert_eq!(bench.saved().control, SessionControl::Active);
    assert_eq!(bench.view().status, SessionStatus::Working);
    assert_eq!(bench.log(), ["a sent", "a taken", "turn ended: Error", "agent exited: Unexpected"]);
}

#[tokio::test]
async fn a_turn_cancelled_without_a_stop_is_recorded_as_cancelled_and_keeps_the_queue_still() {
    let mut bench = Bench::running_a().await;
    bench.queue("c").await;
    bench.turn_ends(TurnOutcome::Cancelled);
    bench.runs(idle());
    bench.settled().await;
    assert_eq!(bench.log(), ["a sent", "a taken", "turn ended: Cancelled"]);
    assert_eq!(bench.saved().control, SessionControl::Failed { why: Failure::Turn { errors: vec![] } });
    assert_eq!(bench.saved_queue(), [queued("c")]);
    bench.send("d").await;
    assert_eq!(bench.delivery().await.id.as_str(), "d", "c never went");
}

#[tokio::test]
async fn a_turns_end_is_one_entry_with_all_its_agent_said_of_it() {
    let bench = Bench::running_a().await;
    let (models, tokens) = (vec![ModelName::named("opus")], TokenUsage { output_tokens: 9, ..TokenUsage::default() });
    let end = TurnEnd {
        result: Some("Done".into()),
        duration_ms: Some(1200),
        cost_usd: Some(0.25),
        num_turns: Some(3),
        models: models.clone(),
        tokens: Some(tokens),
        only_compacted: true,
        request_failed: true,
        ..turn_end(TurnOutcome::Error, vec!["usage limit".into()])
    };
    bench.report(WorkerEvent::TurnEnded { run: RunId::new(1), turn: Some("t".into()), end: Box::new(end) });
    bench.settled().await;

    let events = bench.store.read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false).unwrap();
    let ends: Vec<_> = events.iter().filter(|event| matches!(event.body, EventBody::TurnEnded { .. })).collect();
    let [event] = ends[..] else { panic!("expected one entry, got {ends:?}") };
    let EventBody::TurnEnded { started_at_ms: started_at_ms @ Some(_), .. } = event.body else { panic!("no start") };
    let ended = EventBody::TurnEnded {
        reply: None,
        outcome: TurnOutcome::Error,
        result: Some("Done".into()),
        errors: vec!["usage limit".into()],
        duration_ms: Some(1200),
        cost_usd: Some(0.25),
        num_turns: Some(3),
        started_at_ms,
        models,
        tokens: Some(tokens),
        reroutes: vec![],
        only_compacted: true,
        request_failed: true,
    };
    assert_eq!((event.run, &event.body), (Some(RunId::new(1)), &ended));
}
