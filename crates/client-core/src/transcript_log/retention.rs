use std::sync::Arc;

use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use protocol::client::reader::{Body, Delivery, Document, Field, Item, Order, Part, Partial, Writing};
use protocol::client::window::{Change, Delta, Filter, INITIAL_ITEMS, Window};
use protocol::event::{ContentBlock, NoticeLevel};
use protocol::fixtures::item;
use protocol::model::{Place, QueuedPrompt, Seq};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::tail::{DeltaChange, StreamDelta, Tail};

use super::TranscriptLog;

fn document() -> Document {
    Document { chat: "s".into(), child: None }
}

fn update(change: Change, last: u64) -> Delta {
    Delta {
        window: Window::LATEST,
        generation: 0,
        through: Seq::new(last),
        last: Place::new(last),
        earlier: false,
        later: false,
        change,
        waiting: None,
    }
}

fn replacement(newest: Vec<Item>, last: u64) -> Delta {
    update(Change::Replace { newest, complete: true, writing: None, groups: Vec::new() }, last)
}

fn patch(order: Vec<Order>, changed: Vec<Item>) -> Change {
    Change::Patch { order, changed, writing: None, complete: true, groups: Vec::new() }
}

fn notice(seq: u64) -> Item {
    item(Seq::new(seq), Body::Notice { level: NoticeLevel::Info, message: "hello".into() })
}

fn prompt(seq: u64, id: &str) -> Item {
    let body =
        Body::UserPrompt { client_msg_id: Some(id.into()), prompt: Prompt::new("soon"), from: PromptFrom::Person };
    let mut prompt = item(Seq::new(seq), body);
    prompt.delivery = Delivery::Waiting;
    prompt.order.position = Place::new(4);
    prompt
}

#[test]
fn prompts_follow_new_writing_then_move_to_the_rows_that_took_them() {
    let doc = document();
    let mut log = TranscriptLog::default();
    log.add_pending(QueuedPrompt {
        client_msg_id: "first".into(),
        revision: 0,
        prompt: Prompt::new("soon"),
        from: PromptFrom::Person,
        compaction: None,
    });
    let (mut first, mut second) = (prompt(1, "first"), prompt(2, "second"));
    log.deliver(&doc, replacement(vec![first.clone(), second.clone()], 3)).unwrap();
    assert!(log.pending().is_empty());
    assert_eq!(log.waiting_prompts().len(), 2);
    assert_eq!(log.items_at(3).len(), 2);
    assert_eq!(log.loaded_events(), 2);
    assert_eq!(log.prompt_lines().len(), 2);

    let mut tail = Tail::default();
    tail.apply(&StreamDelta {
        message_id: "m".into(),
        subagent: None,
        run: None,
        change: DeltaChange::Text { index: 0, text: "hi".into() },
    });
    log.deliver(&doc, update(Change::Writing(Some(Writing::new(tail))), 3)).unwrap();
    let before = log.clone();
    first.order.position = Place::new(5);
    second.order.position = Place::new(5);
    let saved = item(
        Seq::new(4),
        Body::Assistant {
            message_id: Some("m".into()),
            model: None,
            first_index: Some(0),
            block: Some(ContentBlock::Thinking { form: None, text: "hi".into() }),
        },
    );
    let change = patch(vec![saved.order, first.order, second.order], vec![saved]);
    log.deliver(&doc, update(change, 4)).unwrap();
    assert!(!before.tail().is_empty());
    assert!(log.tail().is_empty());
    assert_eq!(log.items_at(4).len(), 2);
    let moved = log.item_of(Seq::new(2)).unwrap();
    assert_eq!((moved.place, moved.order.position), (Place::new(2), Place::new(5)));

    first.delivery = Delivery::Taken(Seq::new(5));
    second.order.position = Place::new(6);
    let change = patch(vec![first.order, second.order], vec![first]);
    log.deliver(&doc, update(change, 5)).unwrap();
    assert_eq!(log.drawing_seq(Seq::FIRST), Seq::new(5));
    assert_eq!(log.row_of(Seq::new(5)), Some(4));
    assert_eq!(log.waiting_prompts()[0].first().order.id.seq, Seq::new(2));
}

#[test]
fn a_prompt_taken_where_it_was_sent_goes_by_its_own_event() {
    let mut taken = prompt(1, "sent");
    taken.order.position = taken.place;
    taken.delivery = Delivery::Taken(Seq::new(2));
    let mut log = TranscriptLog::default();
    log.deliver(&document(), replacement(vec![taken, notice(2)], 2)).unwrap();

    assert_eq!([1, 2].map(|seq| log.drawing_seq(Seq::new(seq))), [Seq::new(1), Seq::new(2)]);
    assert_eq!([1, 2].map(|seq| log.row_of(Seq::new(seq))), [Some(0), Some(1)]);
}

#[test]
fn a_sparse_window_reuses_expanded_items_and_only_marks_new_or_changed_rows() {
    let doc = document();
    let mut original = notice(30);
    let part = Part { document: doc.clone(), item: original.order.id, field: Field::Body, version: Seq::new(30) };
    original.partials.push(Partial { field: part.field, version: part.version, bytes: 6 });
    let mut log = TranscriptLog::default();
    log.deliver(&doc, replacement(vec![notice(10), original], 30)).unwrap();
    assert!(log.covers(15));
    assert_eq!(log.empty_rows().collect::<Vec<_>>(), [0..9, 10..29]);
    let stale = Part { version: Seq::new(20), ..part.clone() };
    assert!(!log.restore(&stale, "hello!".into()));
    assert!(log.restore(&part, "hello!".into()));
    let old = log.item_at(29).unwrap().order;
    log.take_changes();

    let new = notice(31);
    let change = patch(vec![old, new.order], vec![new]);
    let delta = Delta { earlier: true, ..update(change, 31) };
    log.deliver(&doc, delta.clone()).unwrap();
    assert_eq!(log.take_changes().rows, Some(30..31));
    assert_eq!(log.item_at(29).unwrap().text(Field::Body), Some("hello!"));
    assert!(!log.covers(15));
    assert!(log.empty_rows().next().is_none());
    assert_eq!(log.loaded_rows(), vec![29..31]);

    log.deliver(&doc, delta).unwrap();
    assert_eq!(log.items().len(), 2);
    let missing = patch(vec![notice(9).order], Vec::new());
    assert_eq!(log.deliver(&doc, update(missing, 31)), Err(rrpc::Error::Malformed));
    assert_eq!(log.items().len(), 2);
}

#[test]
fn a_partial_message_preserves_its_first_index_and_every_member() {
    let block = |member| {
        let body = Body::Assistant {
            message_id: None,
            model: None,
            first_index: Some(12),
            block: Some(ContentBlock::Thinking { form: None, text: format!("{member}") }),
        };
        let mut value = item(Seq::FIRST, body);
        value.order.id.member = member;
        value
    };
    let mut clipped = block(5);
    let part = Part { document: document(), item: clipped.order.id, field: Field::Body, version: Seq::FIRST };
    clipped.partials.push(Partial { field: part.field, version: part.version, bytes: 5 });
    let mut log = TranscriptLog::from_items(&document(), vec![block(3), clipped.clone()]);
    assert_eq!(log.items_at(0).len(), 2);
    assert_eq!(log.loaded_events(), 1);
    assert_eq!(log.item_of(Seq::FIRST).unwrap().order.id.member, 3);
    assert!(log.item(block(4).order.id).is_none());
    assert_eq!(log.item_row(part.item), Some(0));
    log.take_changes();
    let before = log.clone();
    assert!(!log.restore(&part, "five".into()));
    assert!(log.restore(&part, "fifth".into()));
    assert_eq!(log.take_changes().rows, Some(0..1));
    assert!(Arc::ptr_eq(&before.items()[0], &log.items()[0]));
    assert_eq!(before.item(part.item), Some(&clipped));
    assert_eq!(log.item(part.item).unwrap().text(Field::Body), Some("fifth"));
    assert_eq!(log.item_at(0), Some(&block(3)));
}

#[test]
fn taking_a_dropped_prompt_changes_both_rows_and_replaces_its_settlement_alias() {
    let mut log = TranscriptLog::default();
    let doc = document();
    let mut moved = prompt(5, "sent");
    moved.place = Place::FIRST;
    moved.order.position = Place::new(2);
    moved.delivery = Delivery::Dropped(Seq::new(11));
    let mut another = notice(12);
    another.order.position = Place::new(3);
    let between = another.order;
    let dropped = Delta { through: Seq::new(12), ..replacement(vec![moved.clone(), another], 3) };
    log.deliver(&doc, dropped).unwrap();
    assert_eq!(log.row_of(Seq::new(11)), Some(1));
    assert!(log.item_of(Seq::new(11)).is_none());
    log.take_changes();

    let taken = Seq::new(13);
    moved.delivery = Delivery::Taken(taken);
    moved.order.position = Place::new(4);
    let mut settlement = item(taken, Body::PromptTaken { prompt: moved.order.id.seq });
    settlement.order.position = moved.order.position;
    let change = patch(vec![between, moved.order, settlement.order], vec![moved, settlement.clone()]);
    log.deliver(&doc, Delta { through: taken, ..update(change, 4) }).unwrap();
    assert_eq!(log.take_changes().rows, Some(1..4));
    assert_eq!(log.row_of(Seq::new(11)), None);
    assert_eq!(log.row_of(taken), Some(3));
    assert_eq!(log.item_of(taken), Some(&settlement));
    assert_eq!(log.row_of(Seq::new(5)), Some(3));
}

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, cases: 32, ..Config::default() })]

    #[test]
    fn replacements_keep_only_the_new_range_and_its_global_positions(
        starts in proptest::collection::vec(1_u64..30_000, 1..10),
        count in 1_u32..=INITIAL_ITEMS,
    ) {
        let mut log = TranscriptLog::default();
        let doc = document();
        for start in starts {
            let end = start + u64::from(count);
            let items = (start..end).map(notice).collect();
            let delta = Delta { earlier: start > 1, ..replacement(items, end - 1) };
            log.deliver(&doc, delta).unwrap();
            prop_assert_eq!(log.items().len(), count as usize);
            prop_assert_eq!(log.loaded_events(), count as usize);
            for seq in start..end {
                prop_assert_eq!(log.row_of(Seq::new(seq)), usize::try_from(seq - 1).ok());
            }
        }
    }
}

#[test]
fn a_send_stays_visible_until_the_reader_reaches_the_saved_prompt() {
    let mut log = TranscriptLog::default();
    log.deliver(&document(), replacement(vec![notice(1)], 1)).unwrap();
    let pending = QueuedPrompt {
        client_msg_id: "later".into(),
        revision: 0,
        prompt: Prompt::new("later"),
        from: PromptFrom::Person,
        compaction: None,
    };
    log.add_pending(pending.clone());
    log.recorded_at(&pending.client_msg_id, Seq::new(3));
    log.progress(Seq::new(2));
    assert_eq!(log.pending(), [pending]);

    let covered = Delta { later: true, ..update(Change::Covered, 3) };
    log.deliver(&document(), covered).unwrap();
    assert!(log.pending().is_empty());
    assert!(log.later());
    assert_eq!(log.row_count(), 3);
    assert_eq!(log.items().len(), 1);
    assert!(!log.covers(1));
}

#[test]
fn later_batches_fill_both_sides_without_hiding_the_first_batch() {
    let mut log = TranscriptLog::default();
    let doc = document();
    let middle = notice(3);
    let window = Window::Around { filter: Filter::Conversation, item: middle.order.id, before: 1, after: 1 };
    let initial = Delta {
        window,
        earlier: true,
        later: true,
        ..update(
            Change::Replace { newest: vec![middle.clone()], complete: false, writing: None, groups: Vec::new() },
            5,
        )
    };
    log.deliver(&doc, initial).unwrap();
    assert!(!log.complete());
    assert_eq!(log.loaded_rows(), vec![2..3]);
    let (earlier, later) = (notice(2), notice(4));
    let order = vec![earlier.order, middle.order, later.order];
    let change = patch(order, vec![later, earlier]);
    log.deliver(&doc, Delta { window, earlier: true, later: true, ..update(change, 5) }).unwrap();
    assert_eq!(log.items().iter().map(|item| item.order.id.seq.get()).collect::<Vec<_>>(), [2, 3, 4]);
    assert_eq!(log.loaded_rows(), vec![1..4]);
    assert!(log.complete());
    let too_many = Delta { window, ..replacement((1..=4).map(notice).collect(), 5) };
    assert_eq!(log.deliver(&doc, too_many), Err(rrpc::Error::Malformed));
    assert_eq!(log.items().len(), 3);
}

#[test]
fn a_question_on_an_older_page_redraws_when_the_answer_changes_elsewhere() {
    use protocol::model::{ChatQuestion, QuestionReply, SentQuestionReply};

    let question = |delivery, reply, withdrawn| {
        let mut held = item(
            Seq::FIRST,
            Body::QuestionAsked {
                question_id: "q".into(),
                questions: vec![ChatQuestion {
                    question: protocol::fixtures::question("Where?", &[], false),
                    context: None,
                }],
                reply,
                withdrawn,
            },
        );
        held.delivery = delivery;
        held
    };
    let mut log = TranscriptLog::default();
    let doc = document();
    let first = question(Delivery::Unreported, None, None);
    let window = Window::Around { filter: Filter::Conversation, item: first.order.id, before: 0, after: 0 };
    log.deliver(&doc, Delta { window, later: true, ..replacement(vec![first], 1000) }).unwrap();
    log.take_changes();

    let show = |log: &mut TranscriptLog, seq, item: Item| {
        let change = patch(vec![item.order], vec![item.clone()]);
        log.deliver(&doc, Delta { window, later: true, ..update(change, seq) }).unwrap();
        assert_eq!(log.take_changes().rows, Some(0..1));
        assert_eq!(log.item_at(0), Some(&item));
        assert!(log.waiting_prompts().is_empty());
    };
    let reply = Some(Box::new(SentQuestionReply {
        prompt: Seq::new(1001),
        reply: QuestionReply {
            by: Some("other".into()),
            answers: vec![protocol::capability::asking::QuestionAnswer::default()],
        },
    }));
    show(&mut log, 1001, question(Delivery::Waiting, reply.clone(), None));
    show(&mut log, 1002, question(Delivery::Dropped(Seq::new(1002)), None, None));
    let mut withdrawn = log.clone();
    show(&mut withdrawn, 1003, question(Delivery::Unreported, None, Some("Found it.".into())));
    show(&mut log, 1003, question(Delivery::Taken(Seq::new(1003)), reply, None));
}
