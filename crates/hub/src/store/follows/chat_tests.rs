use protocol::event::{AgentTask, EventBody, ExitReason, TaskKind, TurnOutcome};
use protocol::fixtures::{allow_once, approval_request, asking, question, to_run, turn_ended};
use protocol::model::{FollowId, RunId, Seq, SessionStatus, StoppedBy};
use protocol::worker::reads::follow_prompt;
use serde_json::{Value, json};

use super::tests::store_with_two_chats;
use crate::store::tests::open_in;
use crate::store::{Saved, SessionChange, StatusChange, Store, StoreError, TurnEdge};

fn follow(store: &Store) -> FollowId {
    let Saved::Follow(id) = store.follow_chat(&"s".into(), &"t".into()).unwrap() else { panic!("missing receipt") };
    id
}

fn news(store: &Store) -> Vec<Value> {
    store.queue(&"s".into()).unwrap().iter().filter_map(|q| follow_prompt(&q.from)).collect()
}

fn ended(outcome: TurnOutcome) -> SessionChange {
    StatusChange { status: SessionStatus::Idle, turn: TurnEdge::Ends(Some(outcome)), background_tasks: None }.into()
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
    assert!(news(&store).is_empty());
    let target = "t".into();
    let event = turn_ended(TurnOutcome::Success);
    let change = StatusChange {
        status: SessionStatus::Background,
        turn: TurnEdge::Ends(Some(TurnOutcome::Success)),
        background_tasks: Some(vec![AgentTask::new("c", TaskKind::Command), AgentTask::new("d", TaskKind::Command)]),
    };
    let append = |store: &Store| store.append(&target, None, &event, None, None, Some(change.clone().into()));
    store
        .holding_writes()
        .execute_batch(
            "CREATE TEMP TRIGGER refuse_news BEFORE UPDATE OF queued ON chats
         WHEN OLD.id = 's' BEGIN SELECT RAISE(ABORT, 'queue unavailable'); END",
        )
        .unwrap();
    assert!(matches!(append(&store), Err(StoreError::Database(_))));
    drop(store);

    let store = open_in(dir.path());
    assert!(store.read_events(&target, Seq::FIRST, 1, u64::MAX, false).unwrap().is_empty());
    assert!(news(&store).is_empty());
    let recorded = append(&store).unwrap();
    assert_eq!(recorded.told.chats.len(), 1);
    drop(store);

    let store = open_in(dir.path());
    assert_eq!(
        news(&store),
        [json!({
            "from":"roundhouse","follow_id":id,"follow_ended":false,"chat":"roundhouse://chat/t",
            "happened":"turn_ended","get_transcript_before":recorded.event.seq.next(),"background":{"command":2}
        })]
    );
    assert_eq!(follow(&store), id);
}

#[test]
fn only_an_open_request_wakes_the_follower_and_a_question_preview_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    follow(&store);
    let target = "t".into();
    let request = approval_request("a", to_run("ls")).into();
    let answer = EventBody::ApprovalResolved {
        approval_id: "a".into(),
        decision: Some(Box::new(allow_once())),
        by_setting: true,
    };
    store.append_answered(&target, Some(RunId::new(1)), (&request, None), &answer, SessionChange::default()).unwrap();
    assert!(news(&store).is_empty());
    let asks = asking(vec![question(&"é".repeat(205), &["A", "B"], false), question("Next?", &["C", "D"], false)]);
    let request = approval_request("b", asks).into();
    store.append(&target, None, &request, None, None, None).unwrap();
    let notices = news(&store);
    assert_eq!(notices.len(), 1);
    let asked = &notices[0];
    assert_eq!(asked["happened"], "asked");
    assert_eq!(asked["question_id"], "b");
    assert_eq!(asked["question_count"], 2);
    assert_eq!(asked["first_question"], "é".repeat(200));
    assert_eq!(asked["omitted_chars"], 5);
}

#[test]
fn stopping_a_turn_does_not_stop_the_follow_but_closing_the_target_does() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    let id = follow(&store);
    let target = "t".into();
    let cancelled = turn_ended(TurnOutcome::Cancelled);
    let change = SessionChange { stopped_by: Some(StoppedBy::Person), ..ended(TurnOutcome::Cancelled) };
    store.append(&target, None, &cancelled, None, None, Some(change)).unwrap();
    assert_eq!(follow(&store), id);
    let (_, told) = store.set_session_closed(&target, Some(3)).unwrap();
    assert_eq!(told.changed[0].id, id);
    store.set_session_closed(&target, None).unwrap();
    store.set_session_closed(&target, Some(4)).unwrap();
    let notices = news(&store);
    assert_eq!(notices.len(), 2);
    assert_eq!(notices[0]["happened"], "turn_stopped");
    assert_eq!(notices[0]["stopped_by"], "person");
    assert_eq!(notices[0]["follow_ended"], false);
    assert_eq!(notices[1]["happened"], "chat_closed");
    assert_eq!(notices[1]["follow_ended"], true);
}

#[test]
fn an_archive_stopping_a_turn_tells_followers_it_was_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    follow(&store);
    let exit =
        EventBody::AgentExited { reason: ExitReason::Requested, code: None, signal: Some(15), stderr_tail: vec![] };
    store.append(&"t".into(), None, &exit, None, None, Some(ended(TurnOutcome::Cancelled))).unwrap();
    let notices = news(&store);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["happened"], "turn_stopped");
}

#[test]
fn the_launch_error_is_a_cause_but_the_last_line_before_an_unexpected_exit_isnt() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    follow(&store);
    for reason in [ExitReason::StartFailed, ExitReason::WorkerLost] {
        let event = EventBody::AgentExited { reason, code: Some(1), signal: None, stderr_tail: vec!["x".repeat(507)] };
        store.append(&"t".into(), None, &event, None, None, Some(SessionStatus::Interrupted.into())).unwrap();
    }
    let notices = news(&store);
    assert_eq!(notices.len(), 2);
    assert_eq!(
        notices[0]["failure"],
        json!({"kind":"start_failed","message":"x".repeat(500),"omitted_chars":7,"exit_code":1})
    );
    assert_eq!(notices[1]["failure"], json!({"kind":"worker_lost","exit_code":1}));
}

#[test]
fn the_person_sees_the_plan_heading_but_the_following_agent_gets_only_a_notice() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    let id = follow(&store);
    let asks = protocol::fixtures::plan("# Split parser errors\nDo the work");
    let request = approval_request("plan", asks).into();
    store.append(&"t".into(), None, &request, None, None, None).unwrap();
    let queued = store.queue(&"s".into()).unwrap();
    let [prompt] = queued.as_slice() else { panic!("expected one notice") };
    let protocol::prompt::PromptFrom::Follow { news: protocol::model::FollowNews::Chat { event, .. }, .. } =
        &prompt.from
    else {
        panic!("expected chat news")
    };
    assert_eq!(**event, protocol::model::ChatNews::PlanWaiting { title: Some("Split parser errors".into()) });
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
    let mut other = crate::store::tests::idle_session(1);
    other.session.id = "another".into();
    store.insert_session(&other, None).unwrap();
    store.follow_chat(&other.session.id, &"t".into()).unwrap();
    let request = approval_request("check", to_run("cargo check")).into();
    let appended = store.append(&"t".into(), None, &request, None, None, None).unwrap();
    assert_eq!(appended.told.chats.len(), 2);
    for session in appended.told.chats {
        let [prompt] = session.queued.as_slice() else { panic!("expected one notice") };
        let item = follow_prompt(&prompt.from).unwrap();
        assert_eq!(item["happened"], "permission_requested");
        assert_eq!(item["what"], "to run cargo check");
        assert_eq!(item["requires_person"], true);
    }
}

#[test]
fn a_chat_that_needs_an_account_reports_why_it_could_not_start() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    follow(&store);
    let target = "t".into();
    store.holding_writes().execute("UPDATE chat_execution SET needs_an_account = 1 WHERE chat_id = 't'", []).unwrap();
    let error = EventBody::AgentExited {
        reason: ExitReason::StartFailed,
        code: None,
        signal: None,
        stderr_tail: vec!["No account available".into()],
    };
    store.append(&target, None, &error, None, None, None).unwrap();
    assert_eq!(news(&store)[0]["failure"], json!({"kind":"no_account","message":"No account available"}));
}
