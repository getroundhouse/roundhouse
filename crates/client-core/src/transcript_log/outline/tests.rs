use protocol::client::reader::Document;
use protocol::client::transcripts::OutlineChange;
use protocol::client::window::{Change, Delta, Window};
use protocol::event::{ChatEvent, CompactedBy, CompactionOutcome, EventBody};
use protocol::model::{CompactionLine, Place, PromptLine, Seq};
use protocol::prompt::{Prompt, PromptFrom};

use crate::transcript_log::TranscriptLog;
use crate::transcript_log::tests::page;

fn prompt(seq: Seq, text: &str) -> ChatEvent {
    let body = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new(text), from: PromptFrom::Person };
    protocol::fixtures::event(seq, body)
}

fn line(seq: Seq) -> PromptLine {
    PromptLine::of(&prompt(seq, "a prompt")).unwrap()
}

fn seqs(log: &TranscriptLog) -> Vec<Seq> {
    log.prompt_lines().map(PromptLine::seq).collect()
}

#[test]
fn a_prompt_recorded_after_the_list_joins_it_in_order() {
    let mut log = TranscriptLog::new(Place::new(600));
    log.list_outline(vec![line(Seq::new(3))], Vec::new());

    log.apply_event(prompt(Seq::new(601), "a prompt"));

    assert_eq!(seqs(&log), [Seq::new(3), Seq::new(601)]);
}

#[test]
fn a_prompt_both_listed_and_given_is_there_once_and_changes_nothing_the_second_time() {
    let mut log = TranscriptLog::new(Place::new(600));
    log.apply_event(prompt(Seq::new(601), "a prompt"));
    let changes = log.outline_changes();

    log.list_outline(vec![line(Seq::new(3)), line(Seq::new(601))], Vec::new());

    assert_eq!(seqs(&log), [Seq::new(3), Seq::new(601)]);
    assert_eq!(log.outline_changes(), changes + 1, "only the prompt it didn't know of is a change");
}

#[test]
fn a_prompt_stays_listed_after_its_page_is_dropped() {
    let mut log = TranscriptLog::new(Place::new(3000));
    let mut first = page(1..251);
    first[9] = prompt(Seq::new(10), "far back");
    for event in first.into_iter().chain(page(251..3001)) {
        log.apply_event(event);
    }
    assert!(log.item_at(9).is_none(), "its page is gone");
    assert_eq!(seqs(&log), [Seq::new(10)]);
}

#[test]
fn a_complete_empty_outline_replaces_provisional_lines_from_the_visible_window() {
    let mut log = TranscriptLog::new(Place::new(600));
    log.apply_event(prompt(Seq::new(601), "new"));
    assert!(!log.outline_ready());
    assert_eq!(seqs(&log), [Seq::new(601)]);
    log.replace_outline(Vec::new(), Vec::new());
    assert!(log.outline_ready());
    assert!(seqs(&log).is_empty());
}

#[test]
fn a_prompt_is_drawn_at_its_place_among_the_agents_own_events() {
    let placed = |seq, place| line(seq).placed(Place::new(place));
    let mut log = TranscriptLog::new(Place::new(4));

    // After a subagent's events, so its place isn't its `seq`.
    assert_eq!(log.prompt_row(&placed(Seq::new(10), 4)), 3);
    assert_eq!(log.prompt_row(&placed(Seq::new(3), 0)), 0, "a hub places events from 1, so one at 0 goes first");
    log.apply_event(ChatEvent { place: Place::new(5), ..prompt(Seq::new(12), "a prompt") });
    log.apply_event(ChatEvent { place: Place::new(6), ..taken(Seq::new(13), Seq::new(12)) });
    let given = log.prompt_row(log.prompt_lines().last().unwrap());
    assert_eq!(given, 5, "and so does one the log is given, where it was taken");
}

fn taken(seq: Seq, prompt: Seq) -> ChatEvent {
    ChatEvent { body: EventBody::PromptTaken { prompt }, ..self::prompt(seq, "") }
}

#[test]
fn a_prompt_is_drawn_at_the_end_until_the_agent_takes_it_and_then_where_it_took_it() {
    let mut log = TranscriptLog::new(Place::default());
    log.apply_event(prompt(Seq::new(1), "a prompt"));
    log.apply_event(taken(Seq::new(2), Seq::new(1)));
    log.apply_event(prompt(Seq::new(3), "sent mid-turn"));
    let at = |log: &TranscriptLog| log.prompt_row(log.prompt_lines().last().unwrap());

    assert_eq!(at(&log), 3, "at the end, in the tail, after the log's rows");
    log.apply_event(ChatEvent {
        body: EventBody::AgentState { state: protocol::event::AgentRunState::Running },
        ..prompt(Seq::new(4), "")
    });
    assert_eq!(at(&log), 4, "the end moves on as the log does");
    let changes = log.outline_changes();
    log.apply_event(taken(Seq::new(5), Seq::new(3)));
    assert_eq!(at(&log), 4, "where it was taken");
    assert!(log.outline_changes() > changes, "and the outline hears it moved");
    assert_eq!(log.prompt_row(log.prompt_lines().next().unwrap()), 1, "the first too");
}

/// The prompt's own row draws nothing once it's loaded.
#[test]
fn a_prompt_the_hub_listed_as_settled_is_where_the_hub_says() {
    let mut log = TranscriptLog::new(Place::new(600));
    let settled = protocol::model::SettledAt { seq: Seq::new(9), place: Place::new(7), how: None };
    log.list_outline(vec![line(Seq::new(3)).placed(Place::new(2)).settled_at(settled)], Vec::new());

    assert_eq!(log.prompt_row(log.prompt_lines().next().unwrap()), 6, "at the place it was settled");
    assert_eq!(log.outline_row(Seq::new(3)), Some(6));
    log.apply_event(ChatEvent { body: EventBody::PromptDropped { prompt: Seq::new(3) }, ..prompt(Seq::new(5), "") });
    assert_eq!(log.outline_row(Seq::new(3)), Some(6), "a drop before the taking it heard of doesn't move it");
}

#[test]
fn each_fresh_outline_replaces_old_lines_and_settlements_before_live_changes() {
    use protocol::model::{SettledAt, Settlement};

    let mut log = TranscriptLog::new(Place::new(7));
    let first = Seq::new(3);
    let drop = SettledAt { seq: Seq::new(6), place: Place::new(4), how: Some(Settlement::Dropped) };
    let earlier = line(first).placed(Place::new(2)).settled_at(drop);
    log.replace_outline(vec![earlier.clone()], Vec::new());
    let uncertain =
        SettledAt { seq: Seq::new(7), place: Place::new(5), how: Some(Settlement::Unconfirmed { withdrawn: false }) };
    log.metadata(vec![OutlineChange::Settled { prompt: first, at: uncertain }]);
    assert_eq!(log.outline_row(first), Some(1), "an unconfirmed prompt stays where it was sent");

    let taken = SettledAt { seq: Seq::new(8), place: Place::new(6), how: Some(Settlement::Taken) };
    log.metadata(vec![
        OutlineChange::Settled { prompt: first, at: taken },
        OutlineChange::Prompt { line: line(Seq::new(9)).placed(Place::new(7)), client_msg_id: None },
    ]);
    assert_eq!(seqs(&log), [first, Seq::new(9)]);
    let settled = |log: &TranscriptLog| log.prompt_lines().next().unwrap().settled();
    assert_eq!(settled(&log), Some(taken));
    assert_eq!(log.outline_row(first), Some(5));
    assert_eq!(log.outline_row(Seq::new(9)), Some(7));
    log.replace_outline(vec![earlier], Vec::new());
    assert_eq!(seqs(&log), [first]);
    assert_eq!(settled(&log), Some(drop));
}

fn compaction(seq: Seq, place: u64, compacted: bool) -> ChatEvent {
    let outcome = if compacted {
        let tokens = (Some(467_499), Some(15_694));
        let (by, took_ms, summary) = (CompactedBy::Agent, None, None);
        CompactionOutcome::Compacted { by, before_tokens: tokens.0, after_tokens: tokens.1, took_ms, summary }
    } else {
        CompactionOutcome::Failed { error: None }
    };
    let body = EventBody::AgentCompacted { asked: None, keeping: None, outcome };
    ChatEvent { place: Place::new(place), body, ..prompt(seq, "") }
}

fn compacted(seq: Seq, place: u64) -> CompactionLine {
    CompactionLine::of(&compaction(seq, place, true)).unwrap()
}

fn compaction_seqs(log: &TranscriptLog) -> Vec<Seq> {
    log.compaction_lines().map(|line| line.seq).collect()
}

#[test]
fn a_compaction_both_listed_and_given_is_there_once_and_changes_nothing_the_second_time() {
    let mut log = TranscriptLog::new(Place::new(600));
    log.apply_event(compaction(Seq::new(601), 601, true));
    let changes = log.outline_changes();

    log.list_outline(Vec::new(), vec![compacted(Seq::new(3), 3), compacted(Seq::new(601), 601)]);

    assert_eq!(compaction_seqs(&log), [Seq::new(3), Seq::new(601)]);
    assert_eq!(log.outline_changes(), changes + 1, "only the compaction it didn't know of is a change");
    assert_eq!(seqs(&log), Vec::<Seq>::new(), "and none is a prompt");
}

#[test]
fn a_compaction_is_drawn_at_its_place_among_the_agents_own_events() {
    let log = TranscriptLog::new(Place::new(4));

    // After a subagent's events, so its place isn't its `seq`.
    assert_eq!(log.compaction_row(&compacted(Seq::new(10), 4)), 3);
}

#[test]
fn a_compaction_that_failed_isnt_listed() {
    let mut log = TranscriptLog::new(Place::default());

    log.apply_event(compaction(Seq::new(2), 2, false));

    assert_eq!(log.compaction_lines().len(), 0);
    assert_eq!(log.outline_changes(), 0);
}

#[test]
fn only_prompts_are_listed() {
    let mut log = TranscriptLog::new(Place::default());

    log.apply_event(ChatEvent { body: EventBody::PromptTaken { prompt: Seq::new(1) }, ..prompt(Seq::new(2), "") });

    assert_eq!(log.prompt_lines().len(), 0);
    let notice = EventBody::Notice { level: protocol::event::NoticeLevel::Info, message: "x".into(), subagent: None };
    let changes = log.outline_changes();
    log.apply_event(ChatEvent { body: notice, ..prompt(Seq::new(3), "") });
    assert_eq!(log.outline_changes(), changes, "nothing else changes the outline");
}

#[test]
fn an_offscreen_waiting_prompt_follows_the_tail_when_only_coverage_changes() {
    let doc = Document { chat: "s".into(), child: None };
    let mut log = TranscriptLog::new(Place::new(4));
    let first = line(Seq::FIRST).settled_at(protocol::model::SettledAt {
        seq: Seq::new(2),
        place: Place::new(2),
        how: Some(protocol::model::Settlement::Taken),
    });
    log.replace_outline(vec![first, line(Seq::new(3))], Vec::new());
    assert_eq!(log.outline_row(Seq::new(3)), Some(4));
    let changes = log.outline_changes();
    let delta = Delta {
        window: Window::LATEST,
        through: Seq::new(5),
        last: Place::new(5),
        earlier: false,
        later: true,
        generation: 0,
        change: Change::Covered,
        waiting: None,
    };
    log.deliver(&doc, delta).unwrap();
    assert!(log.outline_changes() > changes);
    assert_eq!(log.outline_row(Seq::new(3)), Some(5));
}

#[test]
fn when_the_outline_arrives_first_the_saved_window_moves_the_tick_to_the_delivery_row() {
    let doc = Document { chat: "s".into(), child: None };
    let mut log = TranscriptLog::default();
    let first = line(Seq::FIRST).settled_at(protocol::model::SettledAt {
        seq: Seq::new(2),
        place: Place::new(2),
        how: Some(protocol::model::Settlement::Taken),
    });
    log.replace_outline(vec![first], vec![]);
    assert_eq!(log.outline_row(Seq::FIRST), Some(0));
    let changes = log.outline_changes();
    let body =
        protocol::client::reader::Body::Notice { level: protocol::event::NoticeLevel::Info, message: "later".into() };
    let newest = vec![protocol::fixtures::item(Seq::new(702), body)];
    let delta = Delta {
        window: Window::LATEST,
        through: Seq::new(702),
        last: Place::new(702),
        earlier: true,
        later: false,
        generation: 0,
        change: Change::Replace { newest, writing: None, complete: true, groups: Vec::new() },
        waiting: None,
    };
    log.deliver(&doc, delta).unwrap();
    assert_eq!(log.outline_row(Seq::FIRST), Some(1));
    assert!(log.outline_changes() > changes, "redraw the cached tick even with the prompt outside the window");
}
