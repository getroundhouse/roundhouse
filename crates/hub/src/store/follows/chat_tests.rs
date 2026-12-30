use protocol::capability::approvals::Asks;
use protocol::client::switches::Switch;
use protocol::event::{AgentTask, EventBody, TaskKind, TurnOutcome};
use protocol::fixtures::{approval_request, asking, question, to_run};
use protocol::model::{ChatId, ChatNews, FollowId, FollowNews, RunId};
use protocol::prompt::PromptFrom;
use protocol::worker::executions::{Execution, Foreground, PromptFailure, RunExit, Said, TurnEnd, WorkerEvent};
use protocol::worker::reads::follow_prompt;
use serde_json::{Value, json};

use super::scripted::turn_ended;
use super::tests::store_with_two_chats;
use crate::lifecycle::{Evidence, Input};
use crate::scheduling::Timing;
use crate::store::tests::{new_chat, open_in};
use crate::store::{FromWorker, Saved, Schedule, Store, lock};

const RUN: RunId = RunId::new(1);

fn follow(store: &Store) -> FollowId {
    let Saved::Follow(id) = store.follow_chat(&"s".into(), &"t".into()).unwrap() else { panic!("missing receipt") };
    id
}

fn news(store: &Store) -> Vec<Value> {
    store.news_in("s").iter().filter_map(|news| follow_prompt(&news.from)).collect()
}

fn exits(requested: bool, exit: RunExit) -> WorkerEvent {
    WorkerEvent::RunExited { run: RUN, requested, during_a_turn: true, exit }
}

fn says(body: EventBody) -> WorkerEvent {
    WorkerEvent::Said { run: RUN, said: Box::new(Said { body, timing: None, raw: None, files: Vec::new() }) }
}

fn asks(id: &str, asks: Asks) -> WorkerEvent {
    says(approval_request(id, asks).into())
}

#[test]
fn a_turn_and_its_news_commit_together_and_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    let id = follow(&store);
    drop(store);

    let store = open_in(dir.path());
    assert_eq!(follow(&store), id);
    assert!(!store.follow_needs_work().unwrap());
    let tasks = vec![AgentTask::new("c", TaskKind::Command), AgentTask::new("d", TaskKind::Command)];
    let running = Execution { tasks, ..hub_scheduling::testing::running() };
    store.hears("t", WorkerEvent::ExecutionChanged(Box::new(running)));
    let ended = store.worker_event("t", turn_ended(TurnOutcome::Success));
    let record =
        |store: &Store| store.record_worker_event(&mut Schedule::new("t".into()), &ended, FromWorker::default());
    lock(&store.writer)
        .execute_batch(
            "CREATE TEMP TRIGGER refuse_news BEFORE INSERT ON scheduled_prompts
             WHEN NEW.session_id = 's' BEGIN SELECT RAISE(ABORT, 'no room'); END",
        )
        .unwrap();
    assert!(record(&store).is_err());
    drop(store);

    let store = open_in(dir.path());
    let before = store.end_of_log(&"t".into()).unwrap();
    assert!(news(&store).is_empty());
    assert_eq!(record(&store).unwrap(), crate::store::Report::Recorded);
    drop(store);

    let store = open_in(dir.path());
    let ended = before.next();
    assert_eq!(store.end_of_log(&"t".into()).unwrap(), ended);
    assert_eq!(
        news(&store),
        [json!({
            "from":"roundhouse","follow_id":id,"follow_ended":false,"chat":"roundhouse://chat/t",
            "happened":"turn_ended","get_transcript_before":ended.next(),"background":{"command":2}
        })]
    );
    assert_eq!(follow(&store), id);
}

#[test]
fn only_a_request_someone_has_to_answer_is_told_and_a_question_preview_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    follow(&store);
    store.seed_switch(Switch::AllowAskedInFullAccess, true).unwrap();
    store.hears("t", asks("a", to_run("ls")));
    assert!(news(&store).is_empty(), "the hub allowed it");

    let questions = vec![question(&"é".repeat(205), &["A", "B"], false), question("Next?", &["C", "D"], false)];
    store.hears("t", asks("b", asking(questions)));
    let [asked] = news(&store).try_into().unwrap();
    assert_eq!(asked["happened"], "asked");
    assert_eq!(asked["question_id"], "b");
    assert_eq!(asked["question_count"], 2);
    assert_eq!(asked["first_question"], "é".repeat(200));
    assert_eq!(asked["omitted_chars"], 5);
}

/// However its agent ends the turn.
#[test]
fn stopping_the_followed_chat_is_told_once_and_leaves_the_follow_until_the_chat_closes() {
    let exits = exits(true, RunExit { code: None, signal: Some(15), stderr_tail: Vec::new(), stopped_work: false });
    for ends in [turn_ended(TurnOutcome::Cancelled), exits] {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_two_chats(dir.path());
        let id = follow(&store);
        store.meets_its_worker("t");

        store.stops("t");
        assert!(news(&store).is_empty(), "it's still stopping");
        store.hears("t", ends.clone());
        store.hears("t", WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
        store.hears("t", WorkerEvent::Stopped);
        assert_eq!(follow(&store), id);
        let told = store.closes("t", true).told;
        assert_eq!(told.changed.iter().map(|follow| &follow.id).collect::<Vec<_>>(), [&id]);
        store.closes("t", false);
        store.closes("t", true);

        let [stopped, closed] = news(&store).try_into().unwrap();
        assert_eq!(stopped["happened"], "turn_stopped", "{ends:?}");
        assert_eq!(stopped["stopped_by"], "person");
        assert_eq!(stopped["follow_ended"], false);
        assert_eq!(closed["happened"], "chat_closed");
        assert_eq!(closed["follow_ended"], true);
    }
}

#[test]
fn a_chat_that_failed_says_why_but_not_what_an_agent_printed_before_it_exited() {
    let printed = vec!["x".repeat(507)];
    let crashed =
        exits(false, RunExit { code: Some(1), signal: None, stderr_tail: printed.clone(), stopped_work: false });
    let turn = |change: fn(&mut TurnEnd)| {
        let WorkerEvent::TurnEnded { turn, mut end } = turn_ended(TurnOutcome::Error) else { unreachable!() };
        change(&mut end);
        WorkerEvent::TurnEnded { turn, end }
    };
    let failures = [
        (crashed, json!({"kind":"agent_exited","exit_code":1})),
        (
            turn(|end| end.errors = vec![" ".into(), "y".repeat(507)]),
            json!({"kind":"turn_error","message":"y".repeat(500),"omitted_chars":7}),
        ),
        (turn(|end| end.request_failed = true), json!({"kind":"request_failed"})),
    ];
    for (event, failure) in failures {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_two_chats(dir.path());
        follow(&store);
        store.hears("t", event);
        let [told] = news(&store).try_into().unwrap();
        assert_eq!((&told["happened"], &told["failure"]), (&json!("failed"), &failure));
    }
}

#[test]
fn losing_the_worker_is_told_only_if_it_cut_a_turn_short() {
    for (foreground, told) in [(Foreground::Running { turn: 1 }, 1), (Foreground::Idle, 0)] {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_two_chats(dir.path());
        follow(&store);
        let execution = Execution { foreground, ..hub_scheduling::testing::running() };
        store.hears("t", WorkerEvent::ExecutionChanged(Box::new(execution)));
        let woken = store.watches("t");
        store.plays("t", |schedule| store.worker_lost(schedule));
        woken();

        let news = news(&store);
        assert_eq!(news.len(), told);
        assert!(news.iter().all(|news| news["failure"] == json!({"kind":"worker_lost"})), "{news:?}");
    }
}

#[test]
fn a_prompt_whose_agent_couldnt_start_says_why() {
    for (needs_an_account, kind) in [(false, "start_failed"), (true, "no_account")] {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_two_chats(dir.path());
        follow(&store);
        let set = "UPDATE chat_execution SET needs_an_account = ? WHERE chat_id = 't'";
        assert_eq!(lock(&store.writer).execute(set, [needs_an_account]).unwrap(), 1);
        store.sends("t", &hub_scheduling::testing::submission("a", Timing::Now));
        let failure = PromptFailure::Launch("No account available".into());
        store.hears("t", WorkerEvent::PromptFailed { prompt: "a".into(), failure });

        let [told] = news(&store).try_into().unwrap();
        assert_eq!(told["failure"], json!({"kind":kind,"message":"No account available"}));
    }
}

#[test]
fn the_person_sees_the_plan_heading_but_the_following_agent_gets_only_a_notice() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    let id = follow(&store);
    store.hears("t", asks("plan", protocol::fixtures::plan("# Split parser errors\nDo the work")));
    let [prompt] = store.news_in("s").try_into().unwrap();
    let PromptFrom::Follow { news: FollowNews::Chat { event, .. }, .. } = &prompt.from else {
        panic!("expected chat news")
    };
    assert_eq!(**event, ChatNews::PlanWaiting { title: Some("Split parser errors".into()) });
    assert_eq!(
        news(&store),
        [
            json!({"from":"roundhouse","follow_id":id,"follow_ended":false,"chat":"roundhouse://chat/t","happened":"plan_waiting","requires_person":true})
        ]
    );
}

#[test]
fn every_follower_gets_the_permission_request_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    follow(&store);
    let other = new_chat("another", "w");
    store.create_chat(&other, crate::store::Creation::Seed).unwrap().unwrap();
    store.follow_chat(&other.id, &"t".into()).unwrap();

    let told = store.hears("t", asks("check", to_run("cargo check"))).told;

    assert_eq!(
        told.chats.into_keys().collect::<Vec<_>>(),
        ["another", "s"].map(ChatId::from),
        "their own tasks don't know yet"
    );
    for chat in ["another", "s"] {
        let [prompt] = store.news_in(chat).try_into().unwrap();
        let item = follow_prompt(&prompt.from).unwrap();
        assert_eq!(item["happened"], "permission_requested");
        assert_eq!(item["what"], "to run cargo check");
        assert_eq!(item["requires_person"], true);
    }
}

/// Each chat of an archived workspace stops on its own, so one can end its turn before the chat following it stops.
#[test]
fn a_chat_that_cant_be_told_doesnt_keep_the_followed_chats_turn_from_being_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    let id = follow(&store);
    store.meets_its_worker("t");
    store.advance_workspace(&"w".into(), Input::ArchiveAnyway, None).unwrap().expect("it was ready");
    store.advances(&"w".into(), Evidence::AdmissionClosed);
    let before = store.end_of_log(&"t".into()).unwrap();

    let told = store.hears("t", turn_ended(TurnOutcome::Cancelled)).told;

    assert_eq!(store.end_of_log(&"t".into()).unwrap(), before.next());
    assert!(told.chats.is_empty() && news(&store).is_empty());
    assert_eq!(store.follow(&id).unwrap().ended, None);
}
