use protocol::capability::asking::QuestionAnswer;
use protocol::event::EventBody;
use protocol::model::{OpenQuestion, Place, QuestionReply, RunId, Seq};
use protocol::worker::sessions::{PromptFailure, RunExit, WorkerEvent};

use super::QuestionChange;
use crate::store::tests::{ask_question, open_in, store_with_session};
use crate::store::{Committed, Places, Scan, Schedule, Store, StoreError};

fn answers(store: &Store, open: &OpenQuestion) -> Vec<u64> {
    let sql = "SELECT source_seq FROM transcript_sources
        WHERE session_id=? AND seq=? AND member=0 AND role='answer' ORDER BY source_seq";
    store
        .reader
        .lock()
        .prepare(sql)
        .unwrap()
        .query_map(rusqlite::params![open.session_id.as_str(), open.seq.get()], crate::store::OneValue::read)
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn response() -> QuestionReply {
    let answer = QuestionAnswer { typed: Some("On main".into()), picked: vec![] };
    QuestionReply { by: Some("other".into()), answers: vec![answer] }
}

fn first_question(store: &Store, through: Option<Seq>) -> EventBody {
    let places = Places { subagent: None, from: Place::new(1), through };
    // Its agent starting comes first.
    let (page, _) = store.read_places(&"s".into(), places, 2, u64::MAX, false).unwrap();
    page.into_iter().map(|event| event.body).find(|body| matches!(body, EventBody::QuestionAsked { .. })).unwrap()
}

fn first_page(store: &Store, through: Option<Seq>) -> Option<QuestionReply> {
    let EventBody::QuestionAsked { reply, .. } = first_question(store, through) else { panic!("no question") };
    reply.map(|sent| sent.reply)
}

fn withdraw(store: &Store, open: &OpenQuestion) -> Result<Option<QuestionChange>, StoreError> {
    let mut schedule = Schedule::new("s".into());
    store.withdraw_question(&mut schedule, RunId::new(1), open.question_id.clone(), "Found it.".into())?;
    Ok(changed(schedule.take_committed().unwrap()))
}

fn changed(committed: Committed) -> Option<QuestionChange> {
    committed.events.into_iter().find_map(|event| event.question)
}

/// Answers with the prompt `message`, and returns its place in the log.
fn send(store: &Store, open: &OpenQuestion, message: &str) -> Result<Seq, StoreError> {
    reply(store, open, response(), message)?;
    Ok(store.submitted(&"s".into(), &message.into()).unwrap().and_then(|sent| sent.at).expect("it goes at once"))
}

fn reply(store: &Store, open: &OpenQuestion, reply: QuestionReply, message: &str) -> Result<(), StoreError> {
    let told = |_: &OpenQuestion, _: &QuestionReply| "On main".into();
    store.reply_to_question(&mut Schedule::new("s".into()), &open.question_id, reply, message.into(), told)
}

#[test]
fn withdrawal_closes_one_card_and_keeps_its_reason_on_the_original_page_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let first = ask_question(&store, "a");
    let id = &first.session_id;
    let key = &first.question_id;
    let other = ask_question(&store, "b");
    let draft = store.draft_question(id, key, &response().answers, 2_000).unwrap();

    let Some(QuestionChange::Closed { question_id, rev }) = withdraw(&store, &first).unwrap() else {
        panic!("no removal")
    };
    let withdrawn = store.get_session(id).unwrap().session.last_seq;
    assert_eq!(question_id, *key);
    assert!(rev > draft.rev);
    assert!(matches!(first_question(&store, Some(other.seq)), EventBody::QuestionAsked { withdrawn: None, .. }));
    drop(store);

    let store = open_in(dir.path());
    assert_eq!(answers(&store, &first), [withdrawn.get()]);
    let original = first_question(&store, None);
    assert!(
        matches!(original, EventBody::QuestionAsked { withdrawn: Some(why), reply: None, .. } if why == "Found it.")
    );
    assert!(matches!(store.draft_question(id, key, &response().answers, 3_000), Err(StoreError::NotFound { .. })));
    assert!(matches!(send(&store, &first, "late"), Err(StoreError::NotFound { .. })));
    assert_eq!(store.submitted(id, &"late".into()).unwrap(), None);
    assert_eq!(store.list_session_records(id).unwrap().open_questions, [other]);
}

/// Its agent can still be asking as it exits, or once another has taken its place.
#[test]
fn only_the_running_agent_that_hears_answers_asks_or_withdraws() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let open = ask_question(&store, "a");
    let ask = |run| {
        let run = RunId::new(run);
        store.ask_question(&mut Schedule::new("s".into()), run, "b".into(), open.questions.clone())
    };
    assert!(matches!(ask(2), Err(StoreError::NotAsking)), "another run");
    let exit = RunExit { code: Some(0), signal: None, stderr_tail: Vec::new(), stopped_work: false };
    store.hears("s", WorkerEvent::RunExited { run: RunId::new(1), requested: true, during_a_turn: false, exit });
    assert!(matches!(ask(1), Err(StoreError::NotAsking)), "it exited");
    assert!(matches!(withdraw(&store, &open), Err(StoreError::NotAsking)), "it exited");

    store.hears("s", WorkerEvent::ExecutionChanged(Box::new(hub_scheduling::testing::running())));
    assert!(matches!(ask(1), Err(StoreError::NotAsking)), "it hears no answers");
    assert_eq!(store.open_questions(&open.session_id).unwrap(), [open]);
}

#[test]
fn an_answer_closes_its_question_as_it_goes_and_appears_on_the_original_page() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let first = ask_question(&store, "a");
    let id = &first.session_id;
    let second = ask_question(&store, "b");
    let listed = store.list_session_records(id).unwrap();
    assert_eq!(listed.open_questions, [first.clone(), second.clone()]);
    let bad = QuestionReply { by: None, answers: vec![] };
    assert!(reply(&store, &first, bad, "bad").is_err());
    assert_eq!(store.submitted(id, &"bad".into()).unwrap(), None);

    let sent = send(&store, &first, "m").unwrap();

    for again in [send(&store, &first, "another").map(drop), withdraw(&store, &first).map(drop)] {
        assert!(matches!(again, Err(StoreError::QuestionAnswered)));
    }
    assert_eq!(first_page(&store, Some(second.seq)), None);
    assert_eq!(first_page(&store, Some(sent)), Some(response()));
    assert_eq!(store.list_session_records(id).unwrap().open_questions, [second]);
    drop(store);
    assert_eq!(first_page(&open_in(dir.path()), None), Some(response()));
}

#[test]
fn closing_discards_the_draft_and_refuses_changes_until_reopened() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let open = ask_question(&store, "a");
    let id = &open.session_id;
    let key = &open.question_id;
    store.draft_question(id, key, &response().answers, 2_000).unwrap();
    store.closes("s", true);
    assert!(store.draft_question(id, key, &response().answers, 2_000).is_err());
    assert!(send(&store, &open, "m").is_err());
    store.hears("s", WorkerEvent::Stopped);
    store.closes("s", false);
    assert!(store.open_question(id, key).unwrap().draft.is_empty());
    assert!(matches!(store.draft_question(id, key, &response().answers, 2_000), Err(StoreError::TypedEarlier)));
    send(&store, &open, "m").unwrap();
}

#[test]
fn an_older_edit_from_another_device_cannot_overwrite_or_restore_a_draft() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let open = ask_question(&store, "a");
    let id = &open.session_id;
    let key = &open.question_id;
    let save = |answers: &[QuestionAnswer], at| store.draft_question(id, key, answers, at);
    let draft = save(&response().answers, 2_000).unwrap();

    assert_eq!(save(&response().answers, 3_000).unwrap(), draft);
    assert!(matches!(save(&[], 2_500), Err(StoreError::TypedEarlier)));
    assert_eq!(store.open_question(id, key).unwrap(), draft);
    save(&[], 4_000).unwrap();
    assert!(matches!(save(&response().answers, 3_500), Err(StoreError::TypedEarlier)));
    assert!(store.open_question(id, key).unwrap().draft.is_empty());
}

#[test]
fn an_undelivered_answer_comes_back_once_as_a_draft_and_one_its_agent_may_have_doesnt() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let open = ask_question(&store, "a");
    let id = &open.session_id;
    let first = send(&store, &open, "first").unwrap();
    let refuse = |store: &Store, prompt: &str| {
        let failure = PromptFailure::Rejected("too long".into());
        changed(store.hears("s", WorkerEvent::PromptFailed { prompt: prompt.into(), failure }))
    };
    let Some(QuestionChange::Opened(again)) = refuse(&store, "first") else { panic!("no reminder") };
    assert_eq!((again.seq, &again.draft), (open.seq, &response().answers));
    assert!(again.rev > open.rev);
    drop(store);

    let store = open_in(dir.path());
    assert_eq!(store.list_session_records(id).unwrap().open_questions, [*again]);
    store.draft_question(id, &open.question_id, &[], i64::MAX).unwrap();
    assert!(refuse(&store, "first").is_none());
    assert!(store.open_question(id, &open.question_id).unwrap().draft.is_empty(), "the person's edit stays");
    let retry = send(&store, &open, "retry").unwrap();
    assert_eq!(answers(&store, &open), [first.get(), retry.get()]);

    store.hands_over("s", &"retry".into());
    store.stops("s");
    assert!(store.open_questions(id).unwrap().is_empty(), "its agent may have it");
    let taken = WorkerEvent::PromptAccepted { prompt: "retry".into(), run: RunId::new(1), turn: None };
    store.hears("s", taken);
    assert!(store.open_questions(id).unwrap().is_empty());
    assert_eq!(first_page(&store, None), Some(response()));
}

#[test]
fn a_search_hit_for_an_answer_jumps_to_the_question_on_an_earlier_page() {
    use std::sync::Arc;
    use std::time::Instant;

    use protocol::client::log::TranscriptScope;
    use protocol::client::transcripts::{PreviewOutcome, SEARCH_TIMEOUT, Search, SearchOutcome};
    use protocol::fixtures::events;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = "s".into();
    store.seed_events(&id, &[(1, events::within("child", events::text("a", "Other work")))]).unwrap();
    let open = ask_question(&store, "a");
    assert_eq!((open.seq, open.place), (Seq::new(3), Place::new(2)));
    store.seed_events(&id, &vec![(3, events::text("b", "Other work")); 600]).unwrap();
    send(&store, &open, "first").unwrap();
    let search = Search { query: "main".into(), scope: TranscriptScope::default() };
    let deadline = Arc::new(Instant::now() + SEARCH_TIMEOUT);
    let scan = Scan::new(&deadline);
    let SearchOutcome::Found { mode, groups } = store.search_groups(&search, &scan, 4096).unwrap() else { panic!() };
    let group = &groups[0];
    assert_eq!(group.count, 1);
    let hit = || match store.preview_match(&search, mode, (&group.workspace, group.newest_ms), 0, &scan).unwrap() {
        PreviewOutcome::Found { exchange, .. } => Some(exchange),
        PreviewOutcome::OutOfRange { count: 0 } => None,
        other @ (PreviewOutcome::OutOfRange { .. } | PreviewOutcome::Invalid(_)) => panic!("{other:?}"),
    };
    let exchange = hit().unwrap();
    assert_eq!((exchange.seq, exchange.place), (open.seq, open.place));
    let failure = PromptFailure::Rejected("too long".into());
    store.hears("s", WorkerEvent::PromptFailed { prompt: "first".into(), failure });
    assert!(hit().is_none());
}
