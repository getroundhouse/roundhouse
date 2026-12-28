use protocol::client::reader::Item;
use protocol::event::{AgentRunState, EventBody, ExitReason, NoticeLevel, TurnOutcome};
use protocol::fixtures::event;
use protocol::model::{Place, Seq, SettledAt, Settlement};
use protocol::prompt::{Prompt, PromptFrom};

use super::PromptState;
use crate::session_log::SessionLog;

fn prompt() -> EventBody {
    EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("steer"), from: PromptFrom::Person }
}

fn notice() -> EventBody {
    EventBody::Notice { level: NoticeLevel::Info, message: "meanwhile".into(), subagent: None }
}

fn log(bodies: Vec<EventBody>) -> SessionLog {
    let mut log = SessionLog::new(Place::default());
    for (at, body) in (1..).zip(bodies) {
        log.apply_event(event(Seq::new(at), body));
    }
    log
}

#[test]
fn a_prompt_waits_until_the_log_says_it_was_taken_or_dropped() {
    let waiting = log(vec![prompt(), notice(), EventBody::PromptTaken { prompt: Seq::new(9) }]);
    let taken = log(vec![prompt(), notice(), EventBody::PromptTaken { prompt: Seq::new(1) }]);
    let dropped = log(vec![prompt(), EventBody::PromptDropped { prompt: Seq::new(1) }]);

    assert_eq!(log(vec![prompt()]).prompt_state(Seq::new(1)), PromptState::Waiting, "just recorded");
    assert_eq!(waiting.prompt_state(Seq::new(1)), PromptState::Waiting, "another prompt's news isn't this one's");
    assert_eq!(taken.prompt_state(Seq::new(1)), PromptState::Taken);
    assert_eq!(dropped.prompt_state(Seq::new(1)), PromptState::Dropped);
    let sent_again = log(vec![
        prompt(),
        EventBody::PromptDropped { prompt: Seq::new(1) },
        EventBody::PromptTaken { prompt: Seq::new(1) },
    ]);
    assert_eq!(sent_again.prompt_state(Seq::new(1)), PromptState::Taken, "another agent took it after all");
}

#[test]
fn only_what_the_log_says_about_the_prompt_settles_it() {
    let ended = EventBody::TurnEnded {
        outcome: TurnOutcome::Success,
        result: None,
        errors: Vec::new(),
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
    };
    let exited =
        EventBody::AgentExited { reason: ExitReason::Unexpected, code: None, signal: None, stderr_tail: vec![] };

    for after in [ended.clone(), EventBody::AgentState { state: AgentRunState::Idle }, exited] {
        assert_eq!(log(vec![prompt(), after.clone()]).prompt_state(Seq::new(1)), PromptState::Waiting, "{after:?}");
    }
    let late = log(vec![prompt(), ended.clone(), ended, EventBody::PromptDropped { prompt: Seq::new(1) }]);
    assert_eq!(late.prompt_state(Seq::new(1)), PromptState::Dropped, "however many turns end first");
}

#[test]
fn a_prompt_far_behind_what_is_loaded_was_settled_long_ago() {
    let mut log = SessionLog::new(Place::default());
    log.apply_event(event(Seq::new(1), prompt()));
    log.apply_event(event(Seq::new(3), notice()));

    assert_eq!(log.prompt_state(Seq::new(1)), PromptState::Taken, "seq 2 isn't loaded");
}

fn taken(prompt: Seq) -> EventBody {
    EventBody::PromptTaken { prompt }
}

fn thought() -> EventBody {
    EventBody::Assistant {
        message_id: None,
        subagent: None,
        model: None,
        blocks: vec![protocol::event::ContentBlock::Thinking { text: "So".into() }],
        first_index: None,
    }
}

fn turn_ended() -> EventBody {
    EventBody::TurnEnded {
        outcome: TurnOutcome::Success,
        result: None,
        errors: Vec::new(),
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
    }
}

fn seqs(prompts: &[&Item]) -> Vec<Seq> {
    prompts.iter().map(|prompt| prompt.order.id.seq).collect()
}

/// The thought is recorded after the prompt, but the agent reads the prompt only after it.
#[test]
fn a_prompt_sent_mid_turn_is_drawn_at_the_end_and_then_where_the_agent_took_it() {
    let mut log = log(vec![prompt(), taken(Seq::new(1)), prompt()]);
    assert_eq!(log.row_drawing(Seq::new(3)), Some(log.row_count()));
    assert_eq!(seqs(&log.waiting_prompts()), [Seq::new(3)]);
    assert_eq!(log.row_drawing(Seq::new(1)), Some(1), "the first prompt was taken straight away");

    log.apply_event(event(Seq::new(4), thought()));
    assert_eq!(log.row_drawing(Seq::new(3)), Some(log.row_count()), "still under what the agent was writing");
    log.apply_event(event(Seq::new(5), taken(Seq::new(3))));

    assert_eq!(log.row_drawing(Seq::new(3)), Some(4));
    assert!(log.waiting_prompts().is_empty());
    assert_eq!(log.item_at(4).unwrap().order.id.seq, Seq::new(3), "the event that took it draws it");
    assert_eq!(log.item_at(1).unwrap().order.id.seq, Seq::FIRST);
    assert!(log.item_at(2).is_none(), "nothing in its original row");
}

#[test]
fn a_prompt_dropped_and_then_taken_is_drawn_where_it_was_taken() {
    let log =
        log(vec![prompt(), notice(), EventBody::PromptDropped { prompt: Seq::new(1) }, notice(), taken(Seq::new(1))]);

    assert_eq!(log.row_drawing(Seq::new(1)), Some(4));
    assert_eq!(log.item_at(2), None, "the drop it was taken after doesn't draw it");
}

/// In a chat from before the hub recorded which prompts were taken, every prompt is unsettled.
#[test]
fn a_prompt_older_than_one_that_was_settled_stays_in_its_own_row() {
    let older = log(vec![prompt(), thought(), turn_ended(), prompt(), thought()]);
    assert_eq!([1, 4].map(|seq| older.row_drawing(Seq::new(seq))), [Some(0), Some(3)], "none was settled");
    assert!(older.waiting_prompts().is_empty());

    let mut went_on = older;
    went_on.apply_event(event(Seq::new(6), turn_ended()));
    went_on.apply_event(event(Seq::new(7), prompt()));
    went_on.apply_event(event(Seq::new(8), taken(Seq::new(7))));
    went_on.apply_event(event(Seq::new(9), prompt()));

    assert_eq!([1, 4].map(|seq| went_on.row_drawing(Seq::new(seq))), [Some(0), Some(3)]);
    assert_eq!(went_on.row_drawing(Seq::new(7)), Some(7));
    assert_eq!(seqs(&went_on.waiting_prompts()), [Seq::new(9)], "only the one sent since");
}

#[test]
fn a_prompt_sent_during_the_last_reply_waits_at_the_end_until_its_taken() {
    let mut log = log(vec![prompt(), taken(Seq::new(1)), prompt(), thought(), turn_ended()]);
    assert_eq!(log.row_drawing(Seq::new(3)), Some(log.row_count()));

    log.apply_event(event(Seq::new(6), taken(Seq::new(3))));

    assert_eq!(log.row_drawing(Seq::new(3)), Some(5), "after the turn's end");
}

#[test]
fn a_prompt_the_hub_lists_as_taken_stays_at_the_end_until_the_event_that_took_it_arrives() {
    let mut log = log(vec![prompt(), taken(Seq::new(1)), prompt()]);
    let line = protocol::model::PromptLine::new(Seq::new(3), "steer", 0).settled_at(SettledAt {
        seq: Seq::new(5),
        place: Place::new(5),
        how: Some(Settlement::Taken),
    });
    log.list_outline(vec![line], Vec::new());

    assert_eq!(log.row_drawing(Seq::new(3)), Some(log.row_count()));
    assert_eq!(seqs(&log.waiting_prompts()), [Seq::new(3)]);
    log.apply_event(event(Seq::new(4), thought()));
    log.apply_event(event(Seq::new(5), taken(Seq::new(3))));
    assert_eq!(log.row_drawing(Seq::new(3)), Some(4));
    assert!(log.waiting_prompts().is_empty());
}

#[test]
fn a_prompt_whose_settling_isnt_loaded_stands_as_the_hubs_list_says() {
    let mut log = SessionLog::new(Place::default());
    log.apply_event(event(Seq::new(1), prompt()));
    log.apply_event(event(Seq::new(3), notice()));
    assert_eq!(log.prompt_state(Seq::new(1)), PromptState::Taken, "guessed, before the hub's list has arrived");

    let dropped = SettledAt { seq: Seq::new(2), place: Place::new(2), how: Some(Settlement::Dropped) };
    log.list_outline(vec![protocol::model::PromptLine::new(Seq::new(1), "steer", 0).settled_at(dropped)], Vec::new());

    assert_eq!(log.prompt_state(Seq::new(1)), PromptState::Dropped);
}

#[test]
fn a_prompt_far_behind_what_is_loaded_is_drawn_in_its_own_row() {
    let mut log = SessionLog::new(Place::default());
    log.apply_event(event(Seq::new(1), prompt()));
    log.apply_event(event(Seq::new(3), notice()));

    assert_eq!(log.row_drawing(Seq::new(1)), Some(0), "seq 2 isn't loaded");
    assert!(log.waiting_prompts().is_empty());
}

#[test]
fn a_prompt_that_moves_changes_the_rows_it_leaves_and_goes_to() {
    let mut log = log(vec![prompt(), taken(Seq::new(1)), prompt(), thought()]);
    let _ = log.take_changes();

    log.apply_event(event(Seq::new(5), taken(Seq::new(3))));
    assert_eq!(log.take_changes().rows, Some(2..6), "its own row, where it's drawn now, and the tail it left");
}

#[test]
fn a_prompt_waits_for_the_agent_from_when_its_sent_until_its_taken() {
    let mut log = log(vec![prompt(), taken(Seq::new(1))]);
    assert!(!log.has_prompts_waiting(), "taken");

    log.add_pending(protocol::model::QueuedPrompt {
        intent: None,
        client_msg_id: "m".into(),
        prompt: Prompt::new("steer"),
        from: PromptFrom::Person,
        compaction: None,
    });
    assert!(log.has_prompts_waiting(), "on its way");
    log.apply_event(event(
        Seq::new(3),
        EventBody::UserPrompt {
            client_msg_id: Some("m".into()),
            prompt: Prompt::new("steer"),
            from: PromptFrom::Person,
        },
    ));
    assert!(log.has_prompts_waiting(), "recorded");
    log.apply_event(event(Seq::new(4), taken(Seq::new(3))));

    assert!(!log.has_prompts_waiting());
}
