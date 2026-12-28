use std::sync::Arc;
use std::time::Instant;

use protocol::client::transcripts::{OutlineCursor, OutlineOutcome};
use protocol::event::{CompactedBy, CompactionOutcome, ContentBlock, EventBody};
use protocol::model::{Place, PromptFrom, RevisionNumber, SettledAt, Settlement, Workspace};
use protocol::prompt::Prompt;
use rusqlite::params;

use super::*;
use crate::store::events::tests::prompt;
use crate::store::tests::{idle_session, notice, store_with_session, workspace_w};
use crate::store::{Scan, Store};

fn outline(store: &Store) -> protocol::client::transcripts::Outline {
    let deadline = Arc::new(Instant::now() + waiting::LIMIT);
    let OutlineOutcome::Found(page) = store.outline("s".into(), None, Scan::new(&deadline), 64 * 1024).unwrap() else {
        panic!()
    };
    page
}

fn subagents_message() -> EventBody {
    EventBody::Assistant {
        message_id: None,
        subagent: Some("call-1".into()),
        model: None,
        blocks: vec![ContentBlock::text("x")],
        first_index: None,
    }
}

#[test]
fn every_prompt_is_listed_in_order_as_a_line_and_nothing_else_is() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let append = |body: &EventBody| store.append(&"s".into(), None, body).unwrap();

    append(&prompt("Fix\n  this", 0));
    append(&EventBody::PromptTaken { prompt: Seq::new(1) });
    append(&notice("x"));
    // A subagent's message, which isn't among the agent's events, so the next prompt's place isn't its `seq`.
    append(&subagents_message());
    append(&prompt("", 2));

    let placed = |seq, text, files, place| PromptLine::new(seq, text, files).placed(Place::new(place));
    let taken = placed(Seq::new(1), "Fix this", 0, 1).settled_at(SettledAt {
        seq: Seq::new(2),
        place: Place::new(2),
        how: Some(Settlement::Taken),
    });
    assert_eq!(outline(&store).prompts, [taken, placed(Seq::new(5), "", 2, 4)]);
}

#[test]
fn each_prompt_is_listed_with_the_last_event_that_settled_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let append = |body: &EventBody| store.append(&"s".into(), None, body).unwrap().event;

    append(&prompt("taken", 0));
    append(&subagents_message());
    let taken = append(&EventBody::PromptTaken { prompt: Seq::new(1) });
    append(&prompt("dropped, then taken by the agent after", 0));
    append(&EventBody::PromptDropped { prompt: Seq::new(4) });
    let taken_after = append(&EventBody::PromptTaken { prompt: Seq::new(4) });
    append(&prompt("dropped", 0));
    let dropped = append(&EventBody::PromptDropped { prompt: Seq::new(7) });
    append(&prompt("waiting", 0));
    let sent = append(&prompt("unconfirmed", 0));
    let uncertain = append(&EventBody::PromptUnconfirmed { prompt: sent.seq, withdrawn: false });

    let at = |event: &protocol::event::SessionEvent| SettledAt::of(event).unwrap().1;
    let page = outline(&store);
    page.validate(&"s".into(), None).unwrap();
    let settled: Vec<_> = page.prompts.iter().map(PromptLine::settled).collect();
    assert_eq!(settled, [Some(at(&taken)), Some(at(&taken_after)), Some(at(&dropped)), None, Some(at(&uncertain))]);
    assert_eq!(page.prompts.last().unwrap().settled_place(), Some(sent.place));
    assert_ne!(at(&taken).place.get(), taken.seq.get(), "at its place among the agent's events, as well as its seq");
}

fn compaction(by: CompactedBy, tokens: Option<(u64, u64)>) -> EventBody {
    let outcome = CompactionOutcome::Compacted {
        by,
        before_tokens: tokens.map(|(before, _)| before),
        after_tokens: tokens.map(|(_, after)| after),
        took_ms: Some(51_558),
        summary: Some("What the agent carries on from. ".repeat(100)),
    };
    EventBody::AgentCompacted { asked: None, keeping: None, outcome }
}

/// A client makes its line from the event, so the two must agree, or it would mark the same compaction twice.
#[test]
fn every_compaction_that_compacted_is_listed_in_order_as_its_event_makes_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let append = |body: &EventBody| store.append(&"s".into(), None, body).unwrap().event;

    append(&prompt("Fix this", 0));
    // A subagent's message, which isn't among the agent's events, so the compaction after it isn't placed at its `seq`.
    append(&subagents_message());
    let by_itself = append(&compaction(CompactedBy::Agent, Some((467_499, 15_694))));
    append(&EventBody::CompactionAsked { client_msg_id: None, keeping: None });
    let failed = CompactionOutcome::Failed { error: Some("Not enough messages to compact.".to_string()) };
    append(&EventBody::AgentCompacted { asked: Some(Seq::new(4)), keeping: None, outcome: failed });
    let asked = append(&compaction(CompactedBy::Asked, None));
    append(&EventBody::AgentCompacting { written_chars: Some(16_464) });

    let made: Vec<CompactionLine> = [by_itself, asked].iter().map(|event| CompactionLine::of(event).unwrap()).collect();
    assert_eq!(outline(&store).compactions, made);
    assert_ne!(made[0].place.get(), made[0].seq.get(), "it's at its place among the agent's events");
}

#[test]
fn a_workspaces_prompts_are_listed_oldest_first_across_its_chats() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let chat = |id: &str, workspace: &str| {
        let mut chat = idle_session(1);
        (chat.session.id, chat.session.workspace_id) = (id.into(), workspace.into());
        chat.agent_session_id = Some(id.into());
        store.insert_session(&chat, None).unwrap();
    };
    let elsewhere = Workspace {
        id: "w2".into(),
        name: "birch".into(),
        branch: "birch".into(),
        instance_id: "w2".into(),
        ..workspace_w(1)
    };
    store.insert_workspace(&elsewhere, &crate::store::WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    chat("second", "w");
    chat("other", "w2");
    let sent = |chat: &str, at_ms: i64, text: &str| {
        let seq = store.append(&chat.into(), None, &prompt(text, 0)).unwrap().event.seq;
        let when = "UPDATE events SET ts_ms = ?1 WHERE session_id = ?2 AND seq = ?3";
        lock(&store.writer).execute(when, params![at_ms, chat, seq.get().cast_signed()]).unwrap();
    };

    sent("s", 10, "Fix the login");
    sent("s", 30, "Add a test");
    sent("second", 20, "Why does\nit loop?");
    store.append(&"second".into(), None, &notice("x")).unwrap();
    sent("other", 15, "Write the docs");

    let listed = store.workspace_prompt_lines(&"w".into()).unwrap();
    let texts: Vec<&str> = listed.iter().map(PromptLine::text).collect();
    assert_eq!(texts, ["Fix the login", "Why does it loop?", "Add a test"]);
    assert!(store.workspace_prompt_lines(&"missing".into()).unwrap().is_empty());
}

/// A client makes its line from the event, so the two must agree, or it would count the same prompt as changed, or as
/// the person's.
#[test]
fn a_listed_line_is_the_line_its_event_makes() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let long = format!("{}{}", "\n".repeat(300), "word ".repeat(100));
    let texts =
        ["\0a\0b", "\u{1b}[2Jcleared", "abc\u{202E}def", "\"quoted\" \\ back", "👩\u{200D}💻 é", long.as_str(), ""];

    let mut made: Vec<_> = texts
        .iter()
        .enumerate()
        .map(|(files, text)| {
            let event = store.append(&"s".into(), None, &prompt(text, files)).unwrap().event;
            PromptLine::of(&event).unwrap()
        })
        .collect();
    let from = PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: RevisionNumber::FIRST };
    let answer = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("I chose B"), from };
    made.extend(PromptLine::of(&store.append(&"s".into(), None, &answer).unwrap().event));

    assert_eq!(outline(&store).prompts, made);
}

#[test]
fn the_outline_uses_the_whole_log_boundary_and_main_conversation_places() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let deadline = Arc::new(Instant::now() + waiting::LIMIT);
    let read = || outline(&store);
    assert_eq!(read().through, Seq::new(0));
    assert_eq!(
        store.outline("missing".into(), None, Scan::new(&deadline), 1024).unwrap(),
        OutlineOutcome::TranscriptMissing
    );
    let append = |body: EventBody| store.append(&"s".into(), None, &body).unwrap();
    append(prompt("why", 1));
    append(subagents_message());
    append(compaction(CompactedBy::Agent, Some((9, 2))));
    let before = read();
    append(EventBody::PromptTaken { prompt: Seq::new(1) });
    append(subagents_message());
    let after = read();

    assert_eq!(before.through, Seq::new(3));
    assert_eq!(before.prompts[0].settled(), None);
    assert_eq!(after.through, Seq::new(5));
    assert_eq!(after.prompts[0].settled().unwrap().place, Place::new(3));
    assert_eq!(after.compactions, before.compactions);
    assert_eq!(after.compactions[0].place, Place::new(2));
    after.validate(&"s".into(), None).unwrap();
    assert!(matches!(
        store.outline("s".into(), None, Scan::new(&Arc::new(Instant::now())), 1024),
        Err(crate::store::StoreError::OutlineLimit)
    ));
}

#[test]
fn a_later_page_takes_nothing_from_after_the_first_read() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let append = |body: EventBody| store.append(&"s".into(), None, &body).unwrap();
    let deadline = Arc::new(Instant::now() + waiting::LIMIT);
    // Each label needs a separate page, even after shortening it to one line.
    let read = |cursor| store.outline("s".into(), cursor, Scan::new(&deadline), 1024).unwrap();
    append(compaction(CompactedBy::Asked, None));
    append(prompt(&"📦".repeat(8_000), 0));
    append(subagents_message());
    append(prompt(&"📦".repeat(200), 1));
    append(EventBody::PromptDropped { prompt: Seq::new(4) });
    append(EventBody::PromptTaken { prompt: Seq::new(2) });
    append(compaction(CompactedBy::Agent, Some((10, 2))));
    let found = |cursor| {
        let OutlineOutcome::Found(page) = read(cursor) else { panic!() };
        page.validate(&"s".into(), cursor).unwrap();
        assert!(rrpc::encode(&page).unwrap().len() <= 1024);
        page
    };
    let first = found(None);
    assert_eq!(first.compactions[0].seq, Seq::FIRST);
    assert_eq!(first.prompts[0].text(), "📦".repeat(200));
    assert_eq!(first.prompts[0].settled().unwrap().seq, Seq::new(6));
    let through = first.through;
    let cursor = |n| Some(OutlineCursor { through, from: Seq::new(n) });
    assert_eq!(first.next, Some(Seq::new(4)));
    append(EventBody::PromptTaken { prompt: Seq::new(4) });
    append(prompt("later", 0));
    let last = found(cursor(4));
    assert_eq!(last.prompts.len(), 1);
    assert_eq!(last.prompts[0].settled(), None, "the watch says where it was taken since");
    assert_eq!(last.compactions[0].seq, Seq::new(7));
    assert_eq!(last.next, None);
    assert_eq!(last.through, through);
    assert_eq!(read(cursor(3)), OutlineOutcome::CursorExpired);
    assert_eq!(read(cursor(8)), OutlineOutcome::CursorExpired);
    let gone = OutlineCursor { from: Seq::new(4), through: Seq::new(10) };
    assert_eq!(read(Some(gone)), OutlineOutcome::CursorExpired);
    let cancelled = Scan::new(&deadline);
    drop(deadline);
    assert!(matches!(store.outline("s".into(), None, cancelled, 1024), Err(crate::store::StoreError::OutlineLimit)));
}
