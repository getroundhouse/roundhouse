use protocol::event::NoticeLevel;
use protocol::fixtures::event;
use protocol::model::Place;
use protocol::prompt::{Prompt, PromptFrom};
use protocol::tail::DeltaChange;

use super::pages::{PAGE_EVENTS, page_range};
use super::*;

fn notice(seq: Seq) -> SessionEvent {
    event(seq, EventBody::Notice { level: NoticeLevel::Info, message: format!("{seq}"), subagent: None })
}

pub(super) fn page(range: Range<u64>) -> Vec<SessionEvent> {
    range.map(Seq::new).map(notice).collect()
}

pub(super) fn rewritten(range: Range<u64>) -> Vec<SessionEvent> {
    let rewrite =
        |seq| EventBody::Notice { level: NoticeLevel::Info, message: format!("{seq} rewritten"), subagent: None };
    range.map(Seq::new).map(|seq| event(seq, rewrite(seq))).collect()
}

pub(super) fn is_rewritten(event: &SessionEvent) -> bool {
    matches!(&event.body, EventBody::Notice { message, .. } if message.ends_with(" rewritten"))
}

fn places(range: Range<u64>) -> Range<Position> {
    Position::of_place(Place::new(range.start))..Position::of_place(Place::new(range.end))
}

#[test]
fn rows_are_indexed_by_place_whatever_is_loaded() {
    let mut log = SessionLog::new(Place::new(1000));
    assert_eq!(log.row_count(), 1000);
    assert_eq!(log.row(0), Row::Unloaded);
    log.focus_on(300..301, Some(300));
    log.install_page(Position::of_place(Place::new(251)), page(251..501));
    assert!(matches!(log.row(250), Row::Event(e) if e.seq == Seq::new(251)));
    assert_eq!(log.row(249), Row::Unloaded);
    assert_eq!(log.row(500), Row::Unloaded);
}

#[test]
fn it_asks_for_the_page_in_view_first_and_only_once() {
    let mut log = SessionLog::new(Place::new(1000));
    log.focus_on(300..301, Some(300));
    let first = log.pages_to_fetch();
    assert_eq!(first, vec![places(251..501), places(1..251)], "501 on is on its way from the subscription");
    assert!(log.pages_to_fetch().is_empty(), "already in flight");

    log.fetch_failed();
    assert!(log.pages_to_fetch().is_empty(), "a failed fetch isn't asked for again at once");
    log.retry_failed();
    assert_eq!(log.pages_to_fetch(), first, "but is once retrying is allowed, all of it");

    assert!(SessionLog::new(Place::default()).pages_to_fetch().is_empty());
}

#[test]
fn before_a_view_has_looked_nothing_is_fetched() {
    assert!(SessionLog::new(Place::new(1000)).pages_to_fetch().is_empty());
}

#[test]
fn an_installed_page_reports_the_rows_it_filled_and_is_not_fetched_again() {
    let mut log = SessionLog::new(Place::new(800));
    log.focus_on(300..301, Some(300));
    assert_eq!(log.pages_to_fetch(), vec![places(251..501), places(1..251)]);
    log.install_page(Position::of_place(Place::new(1)), page(1..251));
    assert_eq!(log.take_changes().rows, Some(0..250));
    log.install_page(Position::of_place(Place::new(251)), page(251..501));
    assert_eq!(log.take_changes().rows, Some(250..500));
    assert!(log.pages_to_fetch().is_empty());
}

#[test]
fn a_short_last_page_fills_only_the_rows_there_are() {
    let mut log = SessionLog::new(Place::new(300));
    for event in page(1..301) {
        log.apply_event(event);
    }
    log.take_changes();
    log.install_page(Position::of_place(Place::new(251)), page(251..301));
    assert_eq!(log.take_changes().rows, Some(250..300));
}

#[test]
fn it_never_holds_a_whole_long_session() {
    let mut log = SessionLog::new(Place::new(15_000));
    for at in 0..15_000 / PAGE_EVENTS {
        log.focus_on(at * PAGE_EVENTS..at * PAGE_EVENTS + 1, Some(at * PAGE_EVENTS));
        let positions = page_range(at);
        log.install_page(positions.start, page(positions.start.place().get()..positions.end.place().get()));
        assert!(log.loaded_events() <= MAX_LOADED_EVENTS + PAGE_EVENTS);
    }
    // What's near the view and the tail stayed, and what was dropped can be fetched again.
    assert!(matches!(log.row(14_999), Row::Event(_)));
    assert_eq!(log.row(0), Row::Unloaded);
    log.focus_on(0..1, Some(0));
    assert_eq!(log.pages_to_fetch(), vec![places(1..251), places(251..501)]);
}

#[test]
fn live_events_never_build_up_past_the_limit() {
    let mut log = SessionLog::new(Place::default());
    for event in page(1..10_001) {
        log.apply_event(event);
    }
    assert!(log.loaded_events() <= MAX_LOADED_EVENTS + PAGE_EVENTS, "{}", log.loaded_events());
    assert!(matches!(log.row(9_999), Row::Event(_)));
}

#[test]
fn a_prompt_shows_at_once_with_the_tail_then_becomes_the_recorded_event() {
    let mut log = SessionLog::new(Place::new(5));
    log.add_pending(QueuedPrompt {
        intent: None,
        client_msg_id: "m1".into(),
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
    assert!(matches!(log.row(5), Row::Event(_)));
}

#[test]
fn a_typed_compact_on_its_way_becomes_the_compaction_the_hub_records_it_as() {
    let mut log = SessionLog::new(Place::new(5));
    let typed = |id: &str| QueuedPrompt {
        intent: None,
        client_msg_id: id.into(),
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
    let mut log = SessionLog::new(Place::default());
    log.add_pending(QueuedPrompt {
        intent: None,
        client_msg_id: "m1".into(),
        prompt: Prompt::new("hello"),
        from: PromptFrom::Person,
        compaction: None,
    });
    assert_eq!(log.remove_pending(&"m1".into()).unwrap().prompt.text, "hello");
    assert_eq!(log.row_count(), 0);
    assert_eq!(log.remove_pending(&"m1".into()), None);
}

#[test]
fn live_events_grow_the_log_and_replays_do_not() {
    let mut log = SessionLog::new(Place::new(2));
    log.apply_event(notice(Seq::new(3)));
    log.apply_event(notice(Seq::new(3)));
    assert_eq!(log.row_count(), 3);
}

#[test]
fn the_streaming_tail_follows_deltas_and_clears_with_the_finished_message() {
    let mut log = SessionLog::new(Place::default());
    log.apply_delta(&StreamDelta {
        run: None,
        message_id: "m".into(),
        subagent: None,
        change: DeltaChange::Text { index: 0, text: "hi".into() },
    });
    assert!(!log.tail().is_empty());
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
    let mut log = SessionLog::new(Place::default());
    log.add_pending(QueuedPrompt {
        intent: None,
        client_msg_id: "p".into(),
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
        },
    ));

    let changes = log.take_changes();

    assert_eq!(changes, Changes { rows: Some(0..3), turns_ended: 1, requests_fetched: false }, "two rows and the tail");
    assert_eq!(log.take_changes(), Changes::default(), "nothing since");
}

fn placed(seq: Seq, place: u64, body: EventBody) -> SessionEvent {
    SessionEvent { place: Place::new(place), ..event(seq, body) }
}

fn prompt() -> EventBody {
    EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("go"), from: PromptFrom::Person }
}

#[test]
fn a_log_by_place_has_a_row_for_each_place_whatever_seq_its_event_has() {
    let mut log = SessionLog::new(Place::default());
    log.reaches(Place::new(2));

    for event in [
        placed(Seq::new(3), 1, prompt()),
        placed(Seq::new(7), 2, notice(Seq::new(7)).body),
        placed(Seq::new(10), 3, EventBody::PromptTaken { prompt: Seq::new(3) }),
        placed(Seq::new(12), 4, prompt()),
    ] {
        log.apply_event(event);
    }

    assert_eq!(log.row_count(), 4);
    assert!(matches!(log.row(1), Row::Event(e) if e.seq == Seq::new(7)));
    assert_eq!(
        (log.row_of(Seq::new(7)), log.row_of(Seq::new(5))),
        (Some(1), None),
        "seq 5 is another agent's, so it has no row here"
    );
    assert_eq!(log.prompt_state(Seq::new(3)), PromptState::Taken, "the agent took it later in its own events");
    assert_eq!(log.prompt_state(Seq::new(12)), PromptState::Waiting, "nothing after it says the agent has it");
    assert_eq!(
        log.prompt_state(Seq::new(20)),
        PromptState::Waiting,
        "nor after one past its end, which it doesn't hold"
    );
}

#[test]
fn a_log_by_place_fetches_nothing_until_a_view_asks_once_it_knows_how_far_it_goes() {
    let mut log = SessionLog::new(Place::default());

    log.reaches(Place::new(3000));

    assert!(log.pages_to_fetch().is_empty(), "it looks at its last row, whose page comes live");
}

#[test]
fn a_log_by_place_fetches_and_lets_go_of_whole_pages_of_places() {
    let mut log = SessionLog::new(Place::default());
    log.reaches(Place::new(3000));
    log.focus_on(300..301, Some(300));
    assert_eq!(log.pages_to_fetch(), vec![places(251..501), places(1..251), places(501..751)], "by place");

    let events = (251..501).map(|place| placed(Seq::new(place * 2), place, notice(Seq::new(place * 2)).body));
    log.install_page(places(251..501).start, events.collect());

    assert!(matches!(log.row(250), Row::Event(e) if e.seq == Seq::new(502)));
    assert_eq!(log.row_of(Seq::new(502)), Some(250));
    for page in 0..12 {
        log.focus_on(page * PAGE_EVENTS + 1001..page * PAGE_EVENTS + 1001 + 1, Some(page * PAGE_EVENTS + 1001));
        let positions = page_range(page);
        let events = (positions.start.place().get()..positions.end.place().get())
            .map(|p| placed(Seq::new(p * 2), p, notice(Seq::new(p * 2)).body));
        log.install_page(positions.start, events.collect());
    }
    assert!(log.loaded_events() <= MAX_LOADED_EVENTS);
    assert_eq!(log.row_of(Seq::new(502)), None, "let go of with its page");
}

#[test]
fn it_holds_the_rows_it_has_loaded_and_any_past_its_end() {
    let mut log = SessionLog::new(Place::new(11));
    log.install_page(Position::of_place(Place::new(6)), page(6..11));

    assert!(log.holds(5..10));
    assert!(!log.holds(4..10), "the row before isn't loaded");
    assert!(!log.holds(5..11), "nor the one after");
    assert!(log.holds(20..50), "and past its end there are none to hold");
}

#[test]
fn an_event_at_0_is_held_neither_live_nor_by_the_page() {
    let at_0 = || placed(Seq::new(5), 0, notice(Seq::new(5)).body);
    let reaching_2 = || {
        let mut log = SessionLog::new(Place::default());
        log.reaches(Place::new(2));
        log
    };
    let (mut live, mut paged) = (reaching_2(), reaching_2());

    live.apply_event(at_0());
    paged.install_page(Position::of_row(0), vec![at_0()]);

    for log in [live, paged] {
        assert_eq!((log.loaded_events(), log.row_count()), (0, 2));
    }
}

#[test]
fn a_copy_shares_what_it_holds_until_one_of_them_changes_it() {
    let mut log = SessionLog::new(Place::new(2));
    log.apply_event(event(Seq::new(3), prompt()));
    let copy = log.clone();
    let (Row::Event(held), Row::Event(copied)) = (log.row(2), copy.row(2)) else { panic!("the prompt is loaded") };
    assert!(std::ptr::eq(held, copied), "an event is shared, not copied");
    let lines = |log: &SessionLog| log.prompt_lines().map(std::ptr::from_ref).collect::<Vec<_>>();
    assert_eq!(lines(&log), lines(&copy), "so are the outline's lines");

    log.apply_event(event(Seq::new(4), prompt()));
    assert_eq!((log.row_count(), copy.row_count()), (4, 3), "the copy stays as it was");
    assert_eq!((log.prompt_lines().len(), copy.prompt_lines().len()), (2, 1));
}

#[test]
fn a_question_on_an_older_page_is_updated_when_the_answer_arrives() {
    use protocol::model::QuestionReply;
    let mut log = SessionLog::new(Place::new(1000));
    log.focus_on(0..1, Some(0));
    let mut old = page(1..251);
    let questions = serde_json::from_str(r#"[{"text":"Where?"}]"#).unwrap();
    old[0].body = EventBody::QuestionAsked { question_id: "q".into(), questions, reply: None, withdrawn: None };
    log.install_page(Position::of_place(Place::new(1)), old);
    let reply = Box::new(QuestionReply {
        by: Some("other".into()),
        answers: vec![protocol::capability::asking::QuestionAnswer::default()],
    });
    let from = PromptFrom::QuestionReply {
        question_id: "q".into(),
        asked: Seq::new(1),
        asked_at: Place::new(1),
        reply: reply.clone(),
    };
    let answer = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Skipped"), from };
    log.apply_event(event(Seq::new(1001), answer));
    let Row::Event(original) = log.row(0) else { panic!("question disappeared") };
    assert!(matches!(&original.body, EventBody::QuestionAsked { reply: Some(sent), .. }
        if sent.prompt == Seq::new(1001) && sent.reply == *reply));
    let _ = log.take_changes();
    log.apply_event(event(Seq::new(1002), EventBody::PromptDropped { prompt: Seq::new(1001) }));
    assert_eq!(log.take_changes().rows.unwrap().start, 0, "the original question needs to redraw");
    let mut withdrawn = log.clone();
    let body = EventBody::QuestionWithdrawn { question_id: "q".into(), asked: Seq::FIRST, why: "Found it.".into() };
    withdrawn.apply_event(event(Seq::new(1003), body));
    assert_eq!(withdrawn.take_changes().rows.unwrap().start, 0);
    let Row::Event(original) = withdrawn.row(0) else { panic!("question disappeared") };
    assert!(
        matches!(&original.body, EventBody::QuestionAsked { reply: None, withdrawn: Some(why), .. } if why == "Found it.")
    );

    log.apply_event(event(Seq::new(1003), EventBody::PromptTaken { prompt: Seq::new(1001) }));
    assert_eq!(log.take_changes().rows.unwrap().start, 0, "the worker took it after all");
}
