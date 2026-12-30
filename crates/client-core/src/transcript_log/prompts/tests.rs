use protocol::event::{EventBody, NoticeLevel, TurnOutcome};
use protocol::fixtures::event;
use protocol::model::{Place, Seq, SettledAt, Settlement};
use protocol::prompt::{Prompt, PromptFrom};

use super::PromptState;
use crate::transcript_log::{Recorded, TranscriptLog};

fn prompt() -> EventBody {
    EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("steer"), from: PromptFrom::Person }
}

fn notice() -> EventBody {
    EventBody::Notice { level: NoticeLevel::Info, message: "meanwhile".into(), subagent: None }
}

fn log(bodies: Vec<EventBody>) -> TranscriptLog {
    let mut log = TranscriptLog::new(Place::default());
    for (at, body) in (1..).zip(bodies) {
        log.apply_event(event(Seq::new(at), body));
    }
    log
}

#[test]
fn a_prompt_waits_until_an_event_settles_it() {
    let state = |after: &[EventBody]| {
        let log = log([&[prompt()], after].concat());
        PromptState::from(log.item_of(Seq::FIRST).unwrap())
    };
    let first = Seq::FIRST;
    let dropped = || EventBody::PromptDropped { prompt: first };

    assert_eq!(state(&[]), PromptState::Waiting);
    assert_eq!(state(&[thought(), turn_ended()]), PromptState::Waiting, "whatever the agent did since");
    assert_eq!(state(&[taken(first)]), PromptState::Taken);
    assert_eq!(state(&[dropped()]), PromptState::Dropped);
    assert_eq!(state(&[dropped(), taken(first)]), PromptState::Taken, "another agent took it after all");
}

#[test]
fn an_unconfirmed_prompt_keeps_its_row_until_a_late_answer_settles_it() {
    let unconfirmed = |withdrawn| EventBody::PromptUnconfirmed { prompt: Seq::FIRST, withdrawn };
    let mut log = log(vec![prompt(), notice(), unconfirmed(false)]);
    assert_eq!(PromptState::from(log.item_at(0).unwrap()), PromptState::Unconfirmed { withdrawn: false });
    assert!(log.waiting_prompts().is_empty());

    log.apply_event(event(Seq::new(4), unconfirmed(true)));
    assert_eq!(PromptState::from(log.item_at(0).unwrap()), PromptState::Unconfirmed { withdrawn: true });

    log.apply_event(event(Seq::new(5), taken(Seq::FIRST)));
    assert_eq!(PromptState::from(log.item_at(4).unwrap()), PromptState::Taken);
    assert!(log.item_at(0).is_none());
}

#[test]
fn a_settlement_updates_the_answer_on_its_question() {
    use protocol::client::reader::Body;
    use protocol::model::QuestionReply;

    let asked =
        EventBody::QuestionAsked { question_id: "q".into(), questions: Vec::new(), reply: None, withdrawn: None };
    let from = PromptFrom::QuestionReply {
        question_id: "q".into(),
        asked: Seq::FIRST,
        asked_at: Place::FIRST,
        reply: Box::new(QuestionReply { by: None, answers: Vec::new() }),
    };
    let answer = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("yes"), from };
    let prompt = Seq::new(2);
    let mut log = log(vec![asked, answer, EventBody::PromptUnconfirmed { prompt, withdrawn: false }]);
    let question = |log: &TranscriptLog| PromptState::from(log.item_of(Seq::FIRST).unwrap());
    assert_eq!(question(&log), PromptState::Unconfirmed { withdrawn: false });
    log.apply_event(event(Seq::new(4), EventBody::PromptDropped { prompt }));
    assert!(matches!(log.item_of(Seq::FIRST).unwrap().body, Body::QuestionAsked { reply: None, .. }));
    log.apply_event(event(Seq::new(5), taken(prompt)));
    assert_eq!(question(&log), PromptState::Taken);
    assert!(matches!(log.item_of(Seq::FIRST).unwrap().body, Body::QuestionAsked { reply: Some(_), .. }));
}

fn taken(prompt: Seq) -> EventBody {
    EventBody::PromptTaken { prompt }
}

fn thought() -> EventBody {
    EventBody::Assistant {
        message_id: None,
        subagent: None,
        model: None,
        blocks: vec![protocol::event::ContentBlock::Thinking { form: None, text: "So".into() }],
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

fn seqs(prompts: &[Recorded]) -> Vec<Seq> {
    prompts.iter().map(|prompt| prompt.first().order.id.seq).collect()
}

/// The thought is recorded after the prompt, but the agent reads the prompt only after it.
#[test]
fn a_prompt_sent_mid_turn_is_drawn_at_the_end_and_then_where_the_agent_took_it() {
    let mut log = log(vec![prompt(), taken(Seq::new(1)), prompt()]);
    assert_eq!(log.row_of(Seq::new(3)), Some(log.row_count()));
    assert_eq!(seqs(&log.waiting_prompts()), [Seq::new(3)]);
    assert_eq!(log.row_of(Seq::new(1)), Some(1), "the first prompt was taken straight away");

    log.apply_event(event(Seq::new(4), thought()));
    assert_eq!(log.row_of(Seq::new(3)), Some(log.row_count()), "still under what the agent was writing");
    log.apply_event(event(Seq::new(5), taken(Seq::new(3))));

    assert_eq!(log.row_of(Seq::new(3)), Some(4));
    assert!(log.waiting_prompts().is_empty());
    assert_eq!(log.item_at(4).unwrap().order.id.seq, Seq::new(3), "the event that took it draws it");
    assert_eq!(log.item_at(1).unwrap().order.id.seq, Seq::FIRST);
    assert!(log.item_at(2).is_none(), "nothing in its original row");
}

#[test]
fn a_prompt_dropped_and_then_taken_is_drawn_where_it_was_taken() {
    let log =
        log(vec![prompt(), notice(), EventBody::PromptDropped { prompt: Seq::new(1) }, notice(), taken(Seq::new(1))]);

    assert_eq!(log.row_of(Seq::new(1)), Some(4));
    assert_eq!(log.item_at(2), None, "the drop it was taken after doesn't draw it");
}

#[test]
fn a_prompt_sent_during_the_last_reply_waits_at_the_end_until_its_taken() {
    let mut log = log(vec![prompt(), taken(Seq::new(1)), prompt(), thought(), turn_ended()]);
    assert_eq!(log.row_of(Seq::new(3)), Some(log.row_count()));

    log.apply_event(event(Seq::new(6), taken(Seq::new(3))));

    assert_eq!(log.row_of(Seq::new(3)), Some(5), "after the turn's end");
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

    assert_eq!(log.row_of(Seq::new(3)), Some(log.row_count()));
    assert_eq!(seqs(&log.waiting_prompts()), [Seq::new(3)]);
    log.apply_event(event(Seq::new(4), thought()));
    log.apply_event(event(Seq::new(5), taken(Seq::new(3))));
    assert_eq!(log.row_of(Seq::new(3)), Some(4));
    assert!(log.waiting_prompts().is_empty());
}

#[test]
fn a_prompt_that_moves_changes_the_rows_it_leaves_and_goes_to() {
    let mut log = log(vec![prompt(), taken(Seq::new(1)), prompt(), thought()]);
    let _ = log.take_changes();

    log.apply_event(event(Seq::new(5), taken(Seq::new(3))));
    assert_eq!(log.take_changes().rows, Some(2..6), "its own row, where it's drawn now, and the tail it left");
}
