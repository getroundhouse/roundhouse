//! Ending a run so that another can take its place.

use protocol::capability::conversation::Start;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::diagnostic::Report;
use protocol::event::{AgentTask, EventBody, TaskKind, TurnOutcome};
use protocol::model::{ClientDevice, Interaction, RunId, Seq, StoppedBy};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::executions::{
    EndRunOutcome, Execution, PromptFailure, RunExit, StopRequest, TurnEnd, TurnId, WorkerEvent,
};
use test_worker::ExecutionCommand;
use tokio::task::JoinHandle;
use waiting::task::for_signal;

use super::super::{Disposition, Failure, LetGo, ScheduleControl, Submission, Timing, Why};
use super::bench::{Bench, idle, pending, queued, running_turn};

const RUN: RunId = RunId::new(1);

async fn idle_bench() -> Bench {
    let bench = Bench::running_a().await;
    bench.ends_its_turn(1);
    bench.settled().await;
    bench
}

fn let_go(bench: &Bench, force: bool) -> JoinHandle<Result<LetGo, ApiError>> {
    let chat = bench.chat.clone();
    tokio::spawn(async move { chat.let_go_of(RUN, force, Why::Restart).await })
}

async fn outcome(asked: JoinHandle<Result<LetGo, ApiError>>) -> Result<LetGo, ErrorCode> {
    for_signal("whoever asked to hear", asked).await.unwrap().map_err(|error| error.code)
}

fn assert_interrupted(bench: &Bench) {
    let activity = bench.store.activity(&"s".into()).unwrap();
    assert_eq!(activity.control, ScheduleControl::Failed { why: Failure::Exit { code: None, signal: None } });
    assert_eq!(activity.phase, crate::store::scheduling::Phase::Interrupted);
    assert!(activity.held());
}

fn answered(outcome: EndRunOutcome) -> WorkerEvent {
    WorkerEvent::EndRunCompleted { run: RUN, outcome }
}

#[tokio::test]
async fn a_prompt_sent_while_the_run_goes_is_for_the_next_one_and_two_callers_share_the_request() {
    let mut bench = idle_bench().await;
    let first = let_go(&bench, false);
    bench.told_to_end_if_idle(1).await;
    let second = let_go(&bench, false);
    bench.send("b").await;
    assert_eq!(bench.saved_queue(), [pending("b")]);

    bench.agent_goes(1);
    bench.report(answered(EndRunOutcome::Gone));
    let ended = Ok(LetGo::Ended { waiting: false });
    assert_eq!(outcome(first).await, ended);
    assert!(matches!(outcome(second).await, Ok(LetGo::Ended { .. } | LetGo::NotRunning)));
    bench.start_of("b").await;
    assert_eq!(outcome(let_go(&bench, true)).await, Ok(LetGo::NotRunning));
}

#[tokio::test]
async fn work_that_began_on_the_way_keeps_the_run_and_only_force_ends_it() {
    let mut bench = idle_bench().await;
    let asked = let_go(&bench, false);
    bench.told_to_end_if_idle(1).await;
    bench.runs(running_turn(2));
    bench.report(answered(EndRunOutcome::Busy));
    assert_eq!(outcome(asked).await, Ok(LetGo::Interrupts { turn: true, background: 0 }));
    bench.settled().await;
    assert_eq!(outcome(let_go(&bench, false)).await, Ok(LetGo::Interrupts { turn: true, background: 0 }));

    bench.queue("later").await;
    let forced = let_go(&bench, true);
    assert_eq!(bench.commanded().await.command, ExecutionCommand::Stop(StopRequest::End(RUN)));
    let exit = RunExit::default();
    bench.report(WorkerEvent::RunExited { run: RUN, requested: true, during_a_turn: true, exit });
    bench.runs(Execution::without_an_agent());
    bench.report(answered(EndRunOutcome::Gone));
    assert_eq!(outcome(forced).await, Ok(LetGo::Ended { waiting: false }));
    bench.settled().await;
    assert_eq!(bench.disposition("later"), Disposition::Queued, "cutting a turn short holds the queue");
    assert_interrupted(&bench);
    let log = bench.store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap();
    let restarts = log.iter().filter(|event| {
        matches!(&event.body, EventBody::Diagnostic { fact } if matches!(**fact, Report::RestartRequested { .. }))
    });
    assert_eq!(restarts.map(|event| event.run).collect::<Vec<_>>(), [Some(RUN); 2], "only those asked of the worker");
}

/// Its worker takes a waiting task for work, so asking it to end the run only if idle would be refused.
#[tokio::test]
async fn a_run_that_only_waits_ends_without_force_and_says_it_was_waiting() {
    let mut bench = Bench::running_a().await;
    bench.turn_ends(TurnOutcome::Success);
    bench.runs(Execution { tasks: vec![AgentTask::new("wait", TaskKind::Wait)], ..idle() });
    bench.settled().await;

    let asked = let_go(&bench, false);
    assert_eq!(bench.commanded().await.command, ExecutionCommand::Stop(StopRequest::End(RUN)));
    bench.agent_goes(1);
    bench.report(answered(EndRunOutcome::Gone));
    assert_eq!(outcome(asked).await, Ok(LetGo::Ended { waiting: true }));
}

#[tokio::test]
async fn ending_a_run_with_a_command_in_the_background_holds_the_queue_and_ending_one_that_only_waits_doesnt() {
    for (kind, held) in [(TaskKind::Command, true), (TaskKind::Wait, false)] {
        let mut bench = idle_bench().await;
        bench.runs(Execution { tasks: vec![AgentTask::new("task", kind)], ..idle() });
        bench.settled().await;
        let forced = let_go(&bench, true);
        assert_eq!(bench.commanded().await.command, ExecutionCommand::Stop(StopRequest::End(RUN)));
        bench.queue("later").await;
        bench.agent_goes(1);
        bench.report(answered(EndRunOutcome::Gone));
        assert_eq!(outcome(forced).await, Ok(LetGo::Ended { waiting: !held }));

        if held {
            bench.settled().await;
            assert_interrupted(&bench);
            assert_eq!(bench.saved_queue(), [queued("later")]);
        } else {
            bench.start_of("later").await;
            assert_eq!(bench.saved().control, ScheduleControl::Active);
        }
    }
}

#[tokio::test]
async fn a_stop_or_a_lost_connection_tells_whoever_asked_that_the_run_stayed() {
    let mut bench = idle_bench().await;
    let asked = let_go(&bench, false);
    bench.told_to_end_if_idle(1).await;
    bench.chat.stop(StoppedBy::Person).await.unwrap();
    assert_eq!(outcome(asked).await, Err(ErrorCode::Conflict));

    let mut bench = idle_bench().await;
    let asked = let_go(&bench, false);
    bench.told_to_end_if_idle(1).await;
    bench.disconnect().await;
    assert_eq!(outcome(asked).await, Err(ErrorCode::Conflict));
    assert_eq!(outcome(let_go(&bench, true)).await, Err(ErrorCode::Conflict));
}

/// The chat's reply once a request has failed, with its agent gone.
async fn failed(bench: &Bench) -> Seq {
    bench.says(protocol::fixtures::request_failed("refused", None));
    let turn = TurnEnd { request_failed: true, ..super::bench::turn_end(TurnOutcome::Error, vec!["refused".into()]) };
    bench.report(WorkerEvent::TurnEnded { turn: TurnId { run: RUN, number: 1 }, end: Box::new(turn) });
    bench.runs(idle());
    bench.agent_goes(1);
    bench.settled().await;
    bench.store.reply_seq(&"s".into())
}

async fn retry(bench: &Bench, id: &str, reply: Seq) -> bool {
    let prompt = Submission::new(id.into(), Prompt::new("Continue"), PromptFrom::FreshContext, Timing::Now);
    let fresh = "fresh".into();
    bench.chat.change(move |store, chat| store.retry_fresh(chat, reply, Some(&fresh), &prompt)).await.unwrap()
}

#[tokio::test]
async fn one_retry_of_a_failed_request_opens_a_new_conversation_with_the_history_on_the_same_account() {
    let mut bench = Bench::running_a().await;
    let account = "UPDATE chat_execution SET account_id = 'work', account_source = 'hub'";
    bench.store.holding_writes().execute_batch(account).unwrap();
    bench.opens(1, "old");
    let reply = failed(&bench).await;
    let device = ClientDevice { id: "d".into(), name: "Studio".into() };
    bench.chat.change(move |store, chat| store.start_conversation(chat, &device)).await.unwrap();

    assert!(!retry(&bench, "stale", Seq::new(reply.get() - 1)).await);
    assert!(retry(&bench, "first", reply).await);
    assert!(!retry(&bench, "second", reply).await, "another client can't retry it too");

    let Start::Handoff { conversation, history } = bench.start_of("first").await else { panic!("no history") };
    assert_eq!(conversation, Some("fresh".into()));
    assert_eq!(history.len(), 1);
    assert_eq!(bench.saved().interaction, Interaction::Typing);
    let sent = bench.store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap();
    let fresh = |body: &EventBody| matches!(body, EventBody::UserPrompt { from: PromptFrom::FreshContext, .. });
    assert_eq!(sent.iter().filter(|event| fresh(&event.body)).count(), 1);

    bench.fails("first", PromptFailure::Launch("no such program".into()));
    bench.settled().await;
    assert!(!retry(&bench, "third", reply).await);
    bench.send("b").await;
    assert!(matches!(bench.start_of("b").await, Start::Handoff { .. }), "the new conversation is still empty");
    assert_eq!(bench.store.chat_account(&"s".into()).unwrap(), Some("work".into()));
}

#[tokio::test]
async fn a_failed_request_cant_be_retried_afresh_once_a_prompt_is_queued() {
    let bench = Bench::running_a().await;
    let reply = failed(&bench).await;
    bench.queue("b").await;
    assert!(!retry(&bench, "c", reply).await);
}

#[tokio::test]
async fn a_reply_that_succeeded_cant_be_retried_afresh() {
    let bench = idle_bench().await;
    bench.agent_goes(1);
    bench.settled().await;
    let reply = bench.store.reply_seq(&"s".into());
    assert!(!retry(&bench, "b", reply).await);
}
