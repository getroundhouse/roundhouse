use protocol::capability::asking::QuestionAnswer;
use protocol::event::EventBody;
use protocol::model::{OpenQuestion, Place, QuestionReply, Seq};

use super::QuestionChange;
use crate::store::tests::{ask_question, open_in, store_with_session};
use crate::store::{Places, Scan, Store, StoreError};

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
    let (mut page, _) = store.read_places(&"s".into(), places, 1, u64::MAX, false).unwrap();
    page.pop().unwrap().body
}

fn first_page(store: &Store, through: Option<Seq>) -> Option<QuestionReply> {
    let EventBody::QuestionAsked { reply, .. } = first_question(store, through) else { panic!("no question") };
    reply.map(|sent| sent.reply)
}

fn withdraw(open: &OpenQuestion) -> EventBody {
    EventBody::QuestionWithdrawn { question_id: open.question_id.clone(), asked: open.seq, why: "Found it.".into() }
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
    let mut elsewhere = crate::store::tests::idle_session(1);
    elsewhere.session.id = "elsewhere".into();
    store.insert_session(&elsewhere, None).unwrap();

    let foreign = store.append(&elsewhere.session.id, None, &withdraw(&first), None, None, None);
    assert!(matches!(foreign, Err(StoreError::NotFound { .. })));
    assert_eq!(store.open_question(id, key).unwrap(), draft);
    let saved = store.append(id, None, &withdraw(&first), None, None, None).unwrap();
    let Some(QuestionChange::Closed { question_id, rev }) = saved.question else { panic!("no removal") };
    assert_eq!(question_id, *key);
    assert!(rev > draft.rev);
    assert!(matches!(first_question(&store, Some(other.seq)), EventBody::QuestionAsked { withdrawn: None, .. }));
    drop(store);

    let store = open_in(dir.path());
    assert_eq!(answers(&store, &first), [saved.event.seq.get()]);
    let original = first_question(&store, None);
    assert!(
        matches!(original, EventBody::QuestionAsked { withdrawn: Some(why), reply: None, .. } if why == "Found it.")
    );
    assert!(matches!(store.draft_question(id, key, &response().answers, 3_000), Err(StoreError::NotFound { .. })));
    assert!(matches!(
        store.reply_to_question(id, key, response(), "late".into(), |_, _| unreachable!()),
        Err(StoreError::NotFound { .. })
    ));
    assert!(store.queue(id).unwrap().is_empty());
    let drop = EventBody::PromptDropped { prompt: saved.event.seq };
    assert!(store.append(id, None, &drop, None, None, None).unwrap().question.is_none());
    assert_eq!(store.list_session_records(id).unwrap().open_questions, [other]);
}

#[test]
fn delivered_answers_leave_the_subscription_and_appear_on_the_original_page() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let first = ask_question(&store, "a");
    let id = &first.session_id;
    let key = &first.question_id;
    let second = ask_question(&store, "b");
    let listed = store.list_session_records(id).unwrap();
    assert_eq!(listed.open_questions, [first.clone(), second.clone()]);
    let message = "m".into();
    store.reply_to_question(id, key, response(), message, |_, _| "answer".into()).unwrap();
    assert!(matches!(store.append(id, None, &withdraw(&first), None, None, None), Err(StoreError::QuestionAnswered)));
    assert_eq!(first_page(&store, None), None);
    drop(store);

    let store = open_in(dir.path());
    let queued = store.first_queued(id).unwrap().unwrap();
    let body = EventBody::UserPrompt {
        client_msg_id: Some(queued.client_msg_id.clone()),
        prompt: queued.prompt,
        from: queued.from,
    };
    let delivery = store.append(id, None, &body, None, Some(&queued.client_msg_id), None).unwrap();
    let Some(QuestionChange::Closed { question_id, rev }) = delivery.question else { panic!("not removed") };
    assert_eq!(question_id, *key);
    assert!(rev > first.rev);
    assert!(matches!(store.append(id, None, &withdraw(&first), None, None, None), Err(StoreError::NotFound { .. })));
    assert_eq!(first_page(&store, Some(second.seq)), None);
    assert_eq!(first_page(&store, Some(delivery.event.seq)), Some(response()));
    assert_eq!(store.list_session_records(id).unwrap().open_questions, [second]);
    assert!(store.reply_to_question(id, key, response(), "another".into(), |_, _| unreachable!()).is_err());
    assert_eq!(store.first_queued(id).unwrap(), None);
    drop(store);
    assert_eq!(first_page(&open_in(dir.path()), None), Some(response()));
}

#[test]
fn removing_a_queued_answer_opens_the_same_question_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let open = ask_question(&store, "a");
    let id = &open.session_id;
    let key = &open.question_id;
    let draft = store.draft_question(id, key, &response().answers, 2_000).unwrap();
    drop(store);

    let store = open_in(dir.path());
    assert_eq!(store.open_questions(id).unwrap(), std::slice::from_ref(&draft));
    let send = || store.reply_to_question(id, key, response(), "m".into(), |_, _| "answer".into());
    let (answered, _) = send().unwrap();
    assert!(answered.draft.is_empty());
    assert!(answered.rev > draft.rev);
    assert!(matches!(send(), Err(StoreError::QuestionAnswered)));
    assert!(store.draft_question(id, key, &response().answers, 2_000).is_err());
    let queue = store.get_session(id).unwrap().session.queued;
    assert_eq!(open.queued_reply(&queue), Some(&response()));
    store.unqueue_prompt(id, &"m".into()).unwrap();
    let after = store.open_question(id, key).unwrap();
    assert_eq!(after.seq, open.seq);
    assert!(after.draft.is_empty());
    assert!(after.queued_reply(&store.get_session(id).unwrap().session.queued).is_none());
    send().unwrap();
}

#[test]
fn closing_discards_the_draft_and_refuses_changes_until_reopened() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let open = ask_question(&store, "a");
    let id = &open.session_id;
    let key = &open.question_id;
    store.draft_question(id, key, &response().answers, 2_000).unwrap();
    store.set_session_closed(id, Some(3_000)).unwrap();
    assert!(store.draft_question(id, key, &response().answers, 2_000).is_err());
    assert!(store.reply_to_question(id, key, response(), "m".into(), |_, _| unreachable!()).is_err());
    store.set_session_closed(id, None).unwrap();
    assert!(store.open_question(id, key).unwrap().draft.is_empty());
    assert!(matches!(store.draft_question(id, key, &response().answers, 2_000), Err(StoreError::TypedEarlier)));
    let bad = QuestionReply { by: None, answers: vec![] };
    assert!(store.reply_to_question(id, key, bad, "m".into(), |_, _| unreachable!()).is_err());
    assert_eq!(store.first_queued(id).unwrap(), None);
    store.reply_to_question(id, key, response(), "m".into(), |_, _| "answered".into()).unwrap();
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

fn send(store: &Store, open: &OpenQuestion, message: &str) -> Seq {
    let id = &open.session_id;
    store.reply_to_question(id, &open.question_id, response(), message.into(), |_, _| "On main".into()).unwrap();
    let queued = store.first_queued(id).unwrap().unwrap();
    let body = EventBody::UserPrompt {
        client_msg_id: Some(queued.client_msg_id.clone()),
        prompt: queued.prompt,
        from: queued.from,
    };
    store.append(id, None, &body, None, Some(&queued.client_msg_id), None).unwrap().event.seq
}

#[test]
fn dropping_an_answer_restores_it_once_and_an_old_delivery_cannot_replace_a_retry() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let open = ask_question(&store, "a");
    let id = &open.session_id;
    let prompt = send(&store, &open, "first");
    let dropped = EventBody::PromptDropped { prompt };
    let saved = store.append(id, None, &dropped, None, None, None).unwrap();
    let Some(QuestionChange::Opened(again)) = saved.question else { panic!("no reminder") };
    assert_eq!(again.seq, open.seq);
    assert_eq!(again.draft, response().answers);
    assert!(again.rev > open.rev);
    drop(store);

    let store = open_in(dir.path());
    assert_eq!(store.list_session_records(id).unwrap().open_questions, [*again]);
    let record = |body| store.append(id, None, &body, None, None, None).unwrap().question;
    store.draft_question(id, &open.question_id, &[], i64::MAX).unwrap();
    assert!(record(dropped.clone()).is_none());
    assert!(store.open_question(id, &open.question_id).unwrap().draft.is_empty());
    let retry = send(&store, &open, "retry");
    assert_eq!(answers(&store, &open), [prompt.get(), retry.get()]);
    assert!(record(dropped).is_none());
    assert!(store.open_questions(id).unwrap().is_empty());
    assert!(matches!(record(EventBody::PromptDropped { prompt: retry }), Some(QuestionChange::Opened(_))));
    assert!(record(EventBody::PromptTaken { prompt }).is_none());
    assert_eq!(store.open_questions(id).unwrap().len(), 1);
    assert!(matches!(record(EventBody::PromptTaken { prompt: retry }), Some(QuestionChange::Closed { .. })));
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
    assert_eq!((open.seq, open.place), (Seq::new(2), Place::new(1)));
    store.seed_events(&id, &vec![(3, events::text("b", "Other work")); 600]).unwrap();
    let prompt = send(&store, &open, "first");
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
    store.append(&id, None, &EventBody::PromptDropped { prompt }, None, None, None).unwrap();
    assert!(hit().is_none());
    store.append(&id, None, &EventBody::PromptTaken { prompt }, None, None, None).unwrap();
    assert_eq!(hit().unwrap().place, open.place);
}
