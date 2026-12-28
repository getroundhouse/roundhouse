use std::num::NonZeroU32;

use protocol::capability::calls::Call;
use protocol::capability::calls::output::Ended;
use protocol::client::proposals::PageLimit;
use protocol::client::reader::{Delivery, Document, Field, ItemId, Part, PartRead, Span};
use protocol::client::window::{Filter, Window};
use protocol::event::{ContentBlock, EventBody, TaskChange, TaskOutcome};
use protocol::fixtures::events::{command, taken, text, typed_result, user_prompt};
use protocol::fixtures::{self, command_output};
use protocol::model::{Place, PromptFrom, Seq};

use super::scan::snapshot;
use super::{Loaded, ReaderError};
use crate::store::Store;
use crate::store::tests::store_with_session;

pub(super) const ALL: PageLimit = PageLimit { items: NonZeroU32::MAX, bytes: NonZeroU32::MAX };

pub(super) fn doc() -> Document {
    Document { chat: "s".into(), child: None }
}

pub(super) fn append(store: &Store, event: &EventBody) -> Seq {
    store.append(&doc().chat, None, event).unwrap().event.seq
}

fn read(store: &Store, window: Window) -> Loaded {
    store.subscription_batch(&doc(), window, Seq::new(0), None).unwrap()
}

pub(super) fn around(seq: Seq) -> Window {
    Window::Around { filter: Filter::Conversation, item: ItemId { seq, member: 0 }, before: 0, after: 0 }
}

#[test]
fn only_a_subscription_can_wait_for_a_child_that_has_not_started() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let page = read(&store, Window::LATEST);
    assert!(page.complete && page.items.is_empty());
    assert_eq!(page.last, Place::new(0));
    let missing = Document { chat: "other".into(), child: None };
    assert!(matches!(
        store.subscription_batch(&missing, Window::LATEST, page.through, None),
        Err(ReaderError::Missing)
    ));
    let child = Document { child: Some("child".into()), ..doc() };
    let wait = store.subscription_batch(&child, Window::LATEST, page.through, None).unwrap();
    assert!(wait.items.is_empty() && wait.complete);
    assert!(matches!(store.reader_page(&child, None, ALL), Err(ReaderError::Missing)));
    let mut body = text("m", "child only");
    let EventBody::Assistant { subagent, .. } = &mut body else { unreachable!() };
    *subagent = child.child.clone();
    let seq = append(&store, &body);
    let page = store.reader_page(&child, None, ALL).unwrap();
    assert_eq!(page.items[0].text(Field::Body), Some("child only"));
    assert!(read(&store, Window::LATEST).items.is_empty());
    let wrong = around(seq);
    assert!(matches!(store.subscription_batch(&doc(), wrong, seq, None), Err(ReaderError::Missing)));
}

#[test]
fn a_conversation_skips_status_events_in_both_directions_but_follows_new_saves() {
    use protocol::event::AgentRunState;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let first = append(&store, &text("m", "one"));
    let status = EventBody::AgentState { state: AgentRunState::Idle };
    for _ in 0..600 {
        append(&store, &status);
    }
    let latest = Window::LATEST;
    let start = read(&store, latest);
    assert_eq!(start.visible.len(), 1);
    assert_eq!(start.visible[0].id.seq, first);
    assert_eq!(start.through, Seq::new(601));
    assert_eq!(start.last, Place::new(601));
    let end = append(&store, &text("m2", "two"));
    let next = store.subscription_batch(&doc(), latest, start.through, Some(&start.visible)).unwrap();
    assert_eq!(next.items.len(), 1);
    assert_eq!(next.items[0].order.id.seq, end);
    let at = |filter| Window::At { filter, position: Place::new(300), before: 1, after: 0 };
    let jump = read(&store, at(Filter::Conversation));
    assert_eq!(jump.visible, next.visible);
    assert!(jump.complete && !jump.earlier && !jump.later);
    let diagnostics = read(&store, at(Filter::Diagnostics));
    assert_eq!(diagnostics.visible[1].id.seq, Seq::new(300));
    let around = |item, filter| Window::Around { item, filter, before: 1, after: 1 };
    for item in &next.visible {
        assert_eq!(read(&store, around(item.id, Filter::Conversation)).visible, next.visible);
    }
    let hidden = diagnostics.visible[1].id;
    assert_eq!(read(&store, around(hidden, Filter::Diagnostics)).visible.len(), 3);
    assert!(matches!(
        store.subscription_batch(&doc(), around(hidden, Filter::Conversation), end, None),
        Err(ReaderError::Missing)
    ));
    assert_eq!(store.reader_page(&doc(), None, ALL).unwrap().visible, next.visible);
}

#[test]
fn queued_prompts_follow_the_tail_without_reloading_until_one_is_taken() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let first = append(&store, &user_prompt("start"));
    append(&store, &taken(first));
    let a = append(&store, &user_prompt("one"));
    let b = append(&store, &user_prompt("two"));
    let recorded = store.read_events(&doc().chat, Seq::FIRST, 20, u64::MAX, true).unwrap();
    let old = read(&store, Window::LATEST);
    let saved = append(&store, &text("m", "new"));
    let next = store.subscription_batch(&doc(), Window::LATEST, old.through, Some(&old.visible)).unwrap();
    assert_eq!(next.items.len(), 1);
    assert_eq!(next.items[0].order.id.seq, saved);
    assert_eq!(next.items[0].delivery, Delivery::Unreported);
    let waiting = &next.visible[next.visible.len() - 2..];
    assert_eq!([waiting[0].id.seq, waiting[1].id.seq], [a, b]);
    assert!(waiting.iter().all(|order| order.position == next.last.next()));
    let taken_at = append(&store, &taken(a));
    let fresh = store.subscription_batch(&doc(), Window::LATEST, next.through, Some(&next.visible)).unwrap();
    assert!(!fresh.reset && fresh.complete);
    assert_eq!(fresh.items.len(), 1, "only the newly delivered prompt");
    assert_eq!(fresh.items.iter().find(|i| i.order.id.seq == a).unwrap().delivery, Delivery::Taken(taken_at));
    assert_eq!(fresh.visible.last().unwrap().id.seq, b);
    let history = store.read_events(&doc().chat, Seq::FIRST, 20, u64::MAX, true).unwrap();
    assert_eq!(history[2].seq, a);
    assert_eq!(history[..recorded.len()], recorded);
}

#[test]
fn every_prompt_waits_from_the_first_and_settling_one_refreshes_only_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let [first, second, third] = ["first", "second", "third"].map(|text| append(&store, &user_prompt(text)));
    append(&store, &text("m", "unchanged"));
    let mut page = read(&store, Window::LATEST);
    let sent: Vec<_> = page.items[1..].iter().map(|item| (item.order.id.seq, item.delivery)).collect();
    assert_eq!(sent, [first, second, third].map(|seq| (seq, Delivery::Waiting)));

    for prompt in [first, third] {
        let at = append(&store, &taken(prompt));
        page = store.subscription_batch(&doc(), Window::LATEST, page.through, Some(&page.visible)).unwrap();
        let changed: Vec<_> = page.items.iter().map(|item| (item.order.id.seq, item.delivery)).collect();
        assert_eq!(changed, [(prompt, Delivery::Taken(at))]);
    }
    assert_eq!(page.visible.last().unwrap().id.seq, second);
}

#[test]
fn an_answer_settling_outside_the_window_refreshes_its_question() {
    use protocol::capability::asking::QuestionAnswer;
    use protocol::client::reader::{Body, Unconfirmed};
    use protocol::model::QuestionReply;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    for (key, uncertain) in [("branch", false), ("project", true)] {
        let question = crate::store::tests::ask_question(&store, key);
        let window = around(question.seq);
        let answer = |text: &str| {
            let mut event = user_prompt(text);
            let EventBody::UserPrompt { from, .. } = &mut event else { unreachable!() };
            let answers = vec![QuestionAnswer { picked: vec![], typed: Some(text.into()) }];
            *from = PromptFrom::QuestionReply {
                question_id: question.question_id.clone(),
                asked: question.seq,
                asked_at: question.place,
                reply: Box::new(QuestionReply { by: None, answers }),
            };
            append(&store, &event)
        };
        let mut page = read(&store, window);
        let mut update = || {
            page = store.subscription_batch(&doc(), window, page.through, Some(&page.visible)).unwrap();
            assert!(!page.reset && page.complete);
            assert_eq!(page.items, read(&store, window).items);
            page.items[0].delivery
        };
        let first = answer("one");
        assert_eq!(update(), Delivery::Waiting);
        let dropped = append(&store, &EventBody::PromptDropped { prompt: first });
        assert_eq!(update(), Delivery::Dropped(dropped));
        let second = answer("two");
        assert_eq!(update(), Delivery::Waiting);
        if !uncertain {
            let end = append(&store, &taken(second));
            assert_eq!(update(), Delivery::Taken(end));
            continue;
        }
        append(&store, &EventBody::PromptUnconfirmed { prompt: second, withdrawn: true });
        assert_eq!(update(), Delivery::Unreported);
        let question = &page.items[0];
        let Body::QuestionAsked { reply: Some(reply), .. } = &question.body else { panic!() };
        assert_eq!(reply.prompt, second);
        assert_eq!(question.unconfirmed, Some(Unconfirmed { withdrawn: true }));
        let prompt = read(&store, around(second));
        assert_eq!(prompt.items[0].unconfirmed, question.unconfirmed);
        assert_eq!(prompt.items[0].order.position, question.order.position);

        let other = append(&store, &user_prompt("another"));
        append(&store, &taken(other));
        let unchanged = store.subscription_batch(&doc(), window, page.through, Some(&page.visible)).unwrap();
        assert!(unchanged.items.is_empty());
    }
}

#[test]
fn a_jump_starts_at_the_anchor_and_pages_across_blocks_at_one_place() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut event = text("m", "start");
    let EventBody::Assistant { blocks, .. } = &mut event else { unreachable!() };
    blocks.extend((1..80).map(|_| ContentBlock::text("next")));
    let seq = append(&store, &event);
    let at = read(&store, Window::At { filter: Filter::Conversation, position: Place::FIRST, before: 0, after: 0 });
    assert!(at.complete && !at.earlier && at.later);
    assert_eq!(at.visible[0].id.member, 0);
    let item = ItemId { seq, member: 40 };
    let window = Window::Around { filter: Filter::Conversation, item, before: 40, after: 39 };
    let mut page = read(&store, window);
    assert!(page.visible.iter().any(|k| k.id == item) && page.earlier && page.later);
    for _ in 0..2 {
        page = store.subscription_batch(&doc(), window, page.through, Some(&page.visible)).unwrap();
    }
    assert!(page.complete && !page.earlier && !page.later);
    assert!(page.visible.iter().map(|k| k.id.member).eq(0..80));
    let one = store.reader_page(&doc(), None, PageLimit { items: NonZeroU32::MIN, ..ALL }).unwrap();
    assert_eq!(one.visible, at.visible);
    assert!(one.later && !one.complete);
    let rest = store.reader_page(&doc(), Some(at.visible[0]), ALL).unwrap();
    assert!(rest.complete);
    assert_eq!(rest.visible, page.visible[1..]);
}

#[test]
fn two_results_refresh_their_calls_in_one_patch_and_an_outcome_changes_only_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut calls = command("m", "a", "pwd", None);
    let EventBody::Assistant { blocks, .. } = &mut calls else { unreachable!() };
    blocks.push(ContentBlock::Call { id: "b".into(), call: Call::Command(fixtures::typed_command("ls")) });
    let seq = append(&store, &calls);
    let window = Window::Around { filter: Filter::Conversation, item: ItemId { seq, member: 0 }, before: 0, after: 1 };
    let before = read(&store, window);
    append(&store, &text("m", "gap"));
    let mut results = typed_result("b", command_output("second", Some(0), Ended::Exited), false);
    let EventBody::AgentUser { blocks, .. } = &mut results else { unreachable!() };
    blocks.push(fixtures::typed_result(
        "a",
        command_output("first", None, Ended::Backgrounded { task: "job".into() }),
        false,
    ));
    let returned = append(&store, &results);
    let patch = store.subscription_batch(&doc(), window, before.through, Some(&before.visible)).unwrap();
    assert!(!patch.reset && patch.complete);
    assert_eq!(patch.items.len(), 2);
    assert_eq!(patch.items[0].text(Field::Output), Some("first"));
    assert_eq!(patch.items[1].text(Field::Output), Some("second"));
    let result = ItemId { seq: returned, member: 1 };
    assert_eq!(patch.items[0].reply.as_ref().unwrap().source, result);
    assert_eq!(
        read(&store, Window::Around { filter: Filter::Conversation, item: result, before: 0, after: 0 }).items[0]
            .paired,
        Some(before.visible[0].id)
    );
    append(
        &store,
        &EventBody::TaskChanged {
            task: "job".into(),
            call: None,
            change: TaskChange::Ended,
            outcome: Some(TaskOutcome::Failed),
        },
    );
    let outcome = store.subscription_batch(&doc(), window, returned, Some(&patch.visible)).unwrap();
    assert_eq!(outcome.items.len(), 1);
    assert_eq!(outcome.items[0].background.as_ref().unwrap().outcome, Some(TaskOutcome::Failed));
    assert_eq!(outcome.items, read(&store, window).items[..1]);
}

#[test]
fn a_passage_checks_its_version_and_charges_the_complete_utf8_reply() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let item = ItemId { seq: append(&store, &command("m", "run", "pwd", None)), member: 0 };
    let output = format!("{}🌱tail", "a".repeat(65535));
    let result = typed_result("run", command_output(&output, Some(0), Ended::Exited), false);
    let seq = append(&store, &result);
    let part = Part { document: doc(), item, field: Field::Output, version: seq };
    let span = Span { start: 65536, end: 65537 };
    let slice = |part: &Part, bytes| store.read_part(part, span, bytes).unwrap();
    assert_eq!(slice(&Part { version: item.seq, ..part.clone() }, NonZeroU32::MAX), PartRead::Changed);
    let expected =
        PartRead::Slice { part: part.clone(), start: 65535, text: "🌱".into(), total_bytes: output.len() as u64 };
    let bytes = u32::try_from(rrpc::encode(&expected).unwrap().len()).unwrap();
    assert_eq!(slice(&part, NonZeroU32::new(bytes).unwrap()), expected);
    assert_eq!(slice(&part, NonZeroU32::new(bytes - 1).unwrap()), PartRead::LimitTooSmall);
    snapshot(&store, |view| {
        let source = ItemId { seq, member: 0 };
        let chunk = |range| view.output(source, output.len() as u64, range);
        assert_eq!(chunk(Span { start: 65534, end: 65537 }).unwrap(), "a");
        assert!(matches!(chunk(span), Err(ReaderError::Invalid)));
    });
    assert_eq!(store.read_events(&doc().chat, seq, 1, u64::MAX, true).unwrap()[0].body, result);
    store.writer.lock().execute("DELETE FROM command_output", []).unwrap();
    let page = read(&store, around(item.seq));
    assert_eq!(page.items[0].partials[0].bytes, output.len() as u64);
    let direct = store.reader_item(&doc(), page.visible[0]).unwrap();
    assert_eq!(direct.items, page.items);
    assert!(matches!(store.read_part(&part, span, NonZeroU32::MAX), Err(ReaderError::Incomplete)));
}

#[test]
fn finishing_a_child_refreshes_the_launch_even_when_the_start_is_outside_the_window() {
    use protocol::capability::calls::call::Runs;
    use protocol::fixtures::events::{subagent, subagent_ended, subagent_started};
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let seq = append(&store, &subagent("m", "launch", "review", "check", "read", Runs::Background));
    let window = around(seq);
    append(&store, &subagent_started("launch", "review", "check", "read"));
    let before = read(&store, window);
    assert_eq!(before.items[0].invocations.len(), 1);
    assert_eq!(before.items[0].text(Field::Report), None);
    let end = append(&store, &subagent_ended("launch", "done", 0));
    let after = store.subscription_batch(&doc(), window, before.through, Some(&before.visible)).unwrap();
    assert_eq!(after.items.len(), 1);
    assert_eq!(after.items[0].text(Field::Report), Some("done"));
    assert_eq!(after.items[0].version(Field::Report), Some(end));
}

#[test]
fn a_large_inline_reply_gets_its_own_batch_before_clipping() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let body = format!("{}🌱", "x".repeat(super::batch::STORED_LIMIT));
    let seq = append(&store, &text("large", &body));
    let last = append(&store, &text("small", "done"));
    let first = read(&store, Window::LATEST);
    assert!(!first.complete && first.earlier);
    assert_eq!(first.visible.len(), 1);
    assert_eq!(first.visible[0].id.seq, last);
    let next = store.subscription_batch(&doc(), Window::LATEST, first.through, Some(&first.visible)).unwrap();
    assert!(next.complete && !next.earlier);
    assert_eq!(next.visible.len(), 2);
    let item = &next.items[0];
    assert_eq!(item.order.id.seq, seq);
    assert!(item.text(Field::Body).unwrap().len() < 16 * 1024);
    let part = Part { document: doc(), item: item.order.id, field: Field::Body, version: seq };
    let end = body.len() as u64;
    let slice = store.read_part(&part, Span { start: end - 2, end }, NonZeroU32::MAX).unwrap();
    assert!(matches!(slice, PartRead::Slice { text, .. } if text == "🌱"));
    let scan = store.reader_page(&doc(), None, ALL).unwrap();
    assert!(scan.later && !scan.complete);
    assert_eq!(scan.visible, next.visible[..1]);
    assert_eq!(scan.items[0].text(Field::Body), Some(body.as_str()));
    assert!(scan.items[0].partials.is_empty());
    assert_eq!(store.reader_item(&doc(), scan.visible[0]).unwrap().items, scan.items);
    let rest = store.reader_page(&doc(), Some(scan.visible[0]), ALL).unwrap();
    assert!(rest.complete);
    assert_eq!(rest.visible, first.visible);
}

#[test]
fn clipped_inline_text_reads_through_the_last_byte_and_rejects_invalid_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let body = format!("{}🌱", "x".repeat(65536));
    let seq = append(&store, &text("m", &body));
    let page = read(&store, Window::LATEST);
    let item = &page.items[0];
    assert!(item.text(Field::Body).unwrap().len() < body.len());
    let part = Part { document: doc(), item: item.order.id, field: Field::Body, version: seq };
    let slice = |start, end| store.read_part(&part, Span { start, end }, NonZeroU32::MAX);
    assert!(matches!(slice(65537, 65539), Ok(PartRead::Slice { start: 65536, text, .. }) if text == "🌱"));
    for (start, end) in [(0, 0), (2, 1), (65539, 65541), (u64::MAX - 1, u64::MAX)] {
        assert!(matches!(slice(start, end), Err(ReaderError::Invalid)));
    }
}

#[test]
fn approval_rows_resolve_in_either_direction_without_the_other_row_in_view() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let request = fixtures::approval_request("ask", fixtures::to_run("ls"));
    let seq = append(&store, &request.into());
    let before = read(&store, around(seq));
    assert!(before.items[0].approval.is_none());
    let settled =
        append(&store, &EventBody::ApprovalResolved { approval_id: "ask".into(), decision: None, by_setting: false });
    let update = store.subscription_batch(&doc(), around(seq), before.through, Some(&before.visible)).unwrap();
    assert_eq!(update.items[0].approval.as_ref().unwrap().source.seq, settled);
    assert!(read(&store, around(settled)).items[0].request.is_some());
}
