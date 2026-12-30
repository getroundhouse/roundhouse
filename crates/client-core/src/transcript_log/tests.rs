use std::ops::Range;

use protocol::client::reader::{Body, Delivery, Document};
use protocol::event::{ChatEvent, EventBody, NoticeLevel};
use protocol::fixtures::event;
use protocol::model::{Place, QueuedPrompt, Seq};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::tail::{DeltaChange, StreamDelta};

use super::*;

fn notice(seq: Seq) -> ChatEvent {
    event(seq, EventBody::Notice { level: NoticeLevel::Info, message: format!("{seq}"), subagent: None })
}

pub(super) fn page(range: Range<u64>) -> Vec<ChatEvent> {
    range.map(Seq::new).map(notice).collect()
}

#[test]
fn rows_are_indexed_by_place_whatever_is_loaded() {
    let mut log = TranscriptLog::new(Place::new(1000));
    assert_eq!(log.row_count(), 1000);
    assert!(!log.has_messages(), "the chat has only reserved rows");
    assert_eq!(log.item_at(0), None);
    for event in page(251..501) {
        log.apply_event(event);
    }
    assert!(log.has_messages());
    assert!(matches!(log.item_at(250), Some(e) if e.order.id.seq == Seq::new(251)));
    assert_eq!(log.item_at(249), None);
    assert_eq!(log.item_at(500), None);
}

#[test]
fn live_events_never_build_up_past_the_limit() {
    let mut log = TranscriptLog::new(Place::default());
    for event in page(1..10_001) {
        log.apply_event(event);
    }
    assert!(log.loaded_events() <= MAX_LOADED_EVENTS, "{}", log.loaded_events());
    assert!(log.item_at(9_999).is_some());
}

#[test]
fn a_prompt_shows_at_once_with_the_tail_then_becomes_the_recorded_event() {
    let mut log = TranscriptLog::new(Place::new(5));
    log.add_pending(QueuedPrompt {
        client_msg_id: "m1".into(),
        revision: 0,
        prompt: Prompt::new("hello"),
        from: PromptFrom::Person,
        compaction: None,
    });
    assert_eq!(log.row_count(), 5, "it has no row until it's recorded");
    assert_eq!(log.pending()[0].prompt.text, "hello");
    assert_eq!(log.take_changes().rows, Some(5..6), "the tail changed");

    log.apply_event(event(
        Seq::new(6),
        EventBody::UserPrompt {
            client_msg_id: Some("m1".into()),
            prompt: Prompt::new("hello"),
            from: PromptFrom::Person,
        },
    ));
    assert_eq!(log.row_count(), 6);
    assert!(log.pending().is_empty());
    assert_eq!(log.waiting_prompts()[0].first().order.id.seq, Seq::new(6));
}

#[test]
fn a_typed_compact_on_its_way_becomes_the_compaction_the_hub_records_it_as() {
    let mut log = TranscriptLog::new(Place::new(5));
    let typed = |id: &str| QueuedPrompt {
        client_msg_id: id.into(),
        revision: 0,
        prompt: Prompt::new("/compact keep the tests"),
        from: PromptFrom::Person,
        compaction: None,
    };
    log.add_pending(typed("m1"));
    log.add_pending(typed("m2"));

    let keeping = Some("keep the tests".to_string());
    log.apply_event(event(Seq::new(6), EventBody::CompactionAsked { client_msg_id: Some("m1".into()), keeping }));

    assert_eq!(log.pending().iter().map(|p| p.client_msg_id.as_str()).collect::<Vec<_>>(), ["m2"]);
}

#[test]
fn a_prompt_that_could_not_be_sent_can_be_taken_back() {
    let mut log = TranscriptLog::new(Place::default());
    log.add_pending(QueuedPrompt {
        client_msg_id: "m1".into(),
        revision: 0,
        prompt: Prompt::new("hello"),
        from: PromptFrom::Person,
        compaction: None,
    });
    assert!(log.has_messages(), "the pending prompt is visible before the first row arrives");
    assert_eq!(log.remove_pending(&"m1".into()).unwrap().prompt.text, "hello");
    assert!(!log.has_messages());
    assert_eq!(log.row_count(), 0);
    assert_eq!(log.remove_pending(&"m1".into()), None);
}

#[test]
fn live_events_grow_the_log_and_replays_do_not() {
    let mut log = TranscriptLog::new(Place::new(2));
    let message = notice(Seq::new(3));
    log.apply_event(&message);
    log.apply_event(&message);
    assert_eq!(log.row_count(), 3);
}

#[test]
fn the_streaming_tail_follows_deltas_and_clears_with_the_finished_message() {
    let mut log = TranscriptLog::new(Place::default());
    let mut tail = protocol::tail::Tail::default();
    tail.apply(&StreamDelta {
        run: None,
        message_id: "m".into(),
        subagent: None,
        change: DeltaChange::Text { index: 0, text: "hi".into() },
    });
    log.apply_tail(tail);
    assert!(!log.tail().is_empty());
    assert!(log.has_messages(), "the streaming reply is the only message");
    log.apply_event(event(
        Seq::new(1),
        EventBody::Assistant {
            message_id: Some("m".into()),
            subagent: None,
            model: None,
            blocks: vec![],
            first_index: None,
        },
    ));
    assert!(log.tail().is_empty());
}

#[test]
fn changes_gather_into_one_range_until_a_view_looks() {
    let mut log = TranscriptLog::new(Place::default());
    log.add_pending(QueuedPrompt {
        client_msg_id: "p".into(),
        revision: 0,
        prompt: Prompt::new("hi"),
        from: PromptFrom::Person,
        compaction: None,
    });
    log.apply_event(event(
        Seq::new(1),
        EventBody::UserPrompt { client_msg_id: Some("p".into()), prompt: Prompt::new("hi"), from: PromptFrom::Person },
    ));
    log.apply_event(event(
        Seq::new(2),
        EventBody::TurnEnded {
            outcome: protocol::event::TurnOutcome::Success,
            result: None,
            errors: vec![],
            duration_ms: None,
            cost_usd: None,
            num_turns: None,
            started_at_ms: None,
            models: Vec::new(),
            tokens: None,
            reroutes: Vec::new(),
            only_compacted: false,
            request_failed: false,
            reply: None,
        },
    ));

    let changes = log.take_changes();

    assert_eq!(changes, Changes { rows: Some(0..3), waiting: false }, "two rows and the tail");
    assert_eq!(log.take_changes(), Changes::default(), "nothing since");
}

fn placed(seq: Seq, place: u64, body: EventBody) -> ChatEvent {
    ChatEvent { place: Place::new(place), ..event(seq, body) }
}

fn prompt() -> EventBody {
    EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("go"), from: PromptFrom::Person }
}

#[test]
fn a_log_by_place_has_a_row_for_each_place_whatever_seq_its_event_has() {
    let mut log = TranscriptLog::new(Place::new(2));

    for event in [
        placed(Seq::new(3), 1, prompt()),
        placed(Seq::new(7), 2, notice(Seq::new(7)).body),
        placed(Seq::new(10), 3, EventBody::PromptTaken { prompt: Seq::new(3) }),
        placed(Seq::new(12), 4, prompt()),
    ] {
        log.apply_event(event);
    }

    assert_eq!(log.row_count(), 4);
    assert!(matches!(log.item_at(1), Some(e) if e.order.id.seq == Seq::new(7)));
    assert_eq!(
        (log.row_of(Seq::new(7)), log.row_of(Seq::new(5))),
        (Some(1), None),
        "seq 5 is another agent's, so it has no row here"
    );
    let delivery = |seq| log.item_of(Seq::new(seq)).unwrap().delivery;
    assert_eq!(delivery(3), Delivery::Taken(Seq::new(10)), "the agent took it later in its own events");
    assert_eq!(delivery(12), Delivery::Waiting, "nothing after it says the agent has it");
}

#[test]
fn it_holds_the_rows_it_has_loaded_and_any_past_its_end() {
    let mut log = TranscriptLog::new(Place::new(11));
    for event in page(6..11) {
        log.apply_event(event);
    }

    assert!(log.holds(5..10));
    assert!(!log.holds(4..10), "the row before isn't loaded");
    assert!(!log.holds(5..11), "nor the one after");
    assert!(log.holds(20..50), "and past its end there are none to hold");
}

#[test]
fn an_event_at_zero_is_never_loaded() {
    let mut log = TranscriptLog::new(Place::new(2));
    log.apply_event(placed(Seq::new(5), 0, notice(Seq::new(5)).body));
    assert_eq!((log.loaded_events(), log.row_count()), (0, 2));
}

#[test]
fn a_copy_shares_what_it_holds_until_one_of_them_changes_it() {
    let mut log = TranscriptLog::new(Place::new(2));
    log.apply_event(event(Seq::new(3), prompt()));
    let copy = log.clone();
    let at = Seq::new(3);
    let (Some(held), Some(copied)) = (log.item_of(at), copy.item_of(at)) else { panic!("the prompt is loaded") };
    assert!(std::ptr::eq(held, copied), "the item is shared");
    let lines = |log: &TranscriptLog| log.prompt_lines().map(std::ptr::from_ref).collect::<Vec<_>>();
    assert_eq!(lines(&log), lines(&copy), "so are the outline's lines");

    log.apply_event(event(Seq::new(4), prompt()));
    assert_eq!((log.row_count(), copy.row_count()), (4, 3), "the copy stays as it was");
    assert_eq!((log.prompt_lines().len(), copy.prompt_lines().len()), (2, 1));
}

#[test]
fn a_row_that_isn_t_loaded_is_told_from_one_that_draws_nothing() {
    let document = Document { chat: "chat".into(), child: None };
    let items = [2, 4].map(|seq| protocol::fixtures::item(Seq::new(seq), Body::Unknown));
    let mut log = TranscriptLog::from_items(&document, items.into());
    log.earlier = true;
    let items_in = |row| log.row(row).map(|row| row.items().len());

    assert_eq!([0, 1, 2, 3].map(items_in), [None, Some(1), Some(0), Some(1)]);
    assert!(log.drawn(0).is_none());
    assert!(matches!(log.drawn(log.row_count()), Some(Drawn::End(_))), "the end is there whatever is loaded");
}
