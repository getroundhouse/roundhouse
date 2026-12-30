use client_core::transcript_log::TranscriptLog;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::capability::calls::Call;
use protocol::capability::calls::output::Ended;
use protocol::client::reader::{
    Body, Delivery, Document, Field, Hit, Item, ItemId, Part, Partial, Passage, Reply, Span,
};
use protocol::find::Needle;
use protocol::find::transcript::TranscriptQuery;
use protocol::fixtures;
use protocol::model::{RevisionNumber, Seq};
use protocol::prompt::{Prompt, PromptFrom};

use super::count::{At, Counts};
use super::query::{Query, whole};
use super::stepping::{current_version, locate};
use crate::find::{self, FindLook, Spot};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::reveal::Reveal;
use crate::rows::repeated::CallGroups;
use crate::rows::{found_in_message, key_of};
use crate::transcript::Model;

fn document() -> Document {
    Document { chat: "s".into(), child: None }
}

#[gpui_kit::test]
fn abandoning_a_query_cancels_the_wait_for_its_snapshot(cx: &mut TestAppContext) {
    let mut query = Query::new(Needle::new("next").unwrap(), Seq::FIRST);
    let (tx, rx) = flume::bounded::<()>(1);
    query.counting = Some(cx.update(|cx| {
        cx.background_spawn(async move {
            let _ = rx.recv_async().await;
        })
    }));
    cx.run_until_parked();
    assert!(!tx.is_disconnected());
    drop(query);
    cx.run_until_parked();
    assert!(tx.is_disconnected());
}

#[test]
fn a_title_hit_requires_the_current_revision_even_if_both_titles_match() {
    let mut proposal = fixtures::proposal("p");
    let mut model = Model::default();
    let from =
        PromptFrom::ProposalResponse { proposal: proposal.id.clone(), revision: RevisionNumber::FIRST, by: None };
    let item = fixtures::item(Seq::FIRST, Body::UserPrompt { client_msg_id: None, prompt: Prompt::new("yes"), from });
    let mut counts = Counts::default();
    counts.add_page(vec![Hit { order: item.order, count: 1, title: Some(RevisionNumber::FIRST), output: None }]);
    let target = counts.target(counts.first_from(0).unwrap()).unwrap();

    assert!(!current_version(&item, &model, target));
    model.proposals_by_id.insert(proposal.id.clone(), proposal.clone().into());
    assert!(current_version(&item, &model, target));
    proposal.current.number = RevisionNumber(2);
    proposal.current.proposed.title = "SEARCH".into();
    model.proposals_by_id.insert(proposal.id.clone(), proposal.into());
    assert!(!current_version(&item, &model, target));
}

fn command(member: u32) -> Item {
    let command = Call::Command(fixtures::typed_command("echo hit"));
    let block = Some(fixtures::typed_call(&format!("call-{member}"), command));
    let mut item = fixtures::item(
        Seq::new(9),
        Body::Assistant { message_id: Some("group".into()), model: None, first_index: Some(3), block },
    );
    item.order.id.member = member;
    item
}

fn with_output() -> Item {
    let mut item = command(4);
    let output = fixtures::command_output("preview hit", Some(0), Ended::Exited);
    let source = ItemId { seq: Seq::new(50), member: 1 };
    item.reply = Some(Box::new(Reply { source, output, is_error: false, denied: None, images: vec![] }));
    item.partials.push(Partial { field: Field::Output, version: source.seq, bytes: 800_000 });
    item
}

fn inline(item: &Item) -> Hit {
    Hit { order: item.order, count: 1, title: None, output: None }
}

fn passage(item: &Item, start: u64, text: &str, count: u64) -> Hit {
    let version = item.version(Field::Output).unwrap();
    let range = Span { start, end: start + text.len() as u64 };
    Hit { output: Some(Passage { version, range }), count, ..inline(item) }
}

#[test]
fn a_window_starting_halfway_through_the_top_row_cannot_name_the_first_match_yet() {
    let item = command(3);
    let log = TranscriptLog::from_items(&document(), vec![item.clone()]);
    let mut counts = Counts::default();
    counts.add_page(vec![inline(&item)]);

    assert_eq!(super::first_match(&counts, 8, false, &log), None);
    assert_eq!(super::first_match(&counts, 8, true, &log), Some(At { order: item.order, nth: 0 }));
}

#[test]
fn pages_split_a_group_between_members_and_between_passages_without_recounting_a_preview() {
    let last = with_output();
    let mut query = Query::new(Needle::new("hit").unwrap(), Seq::FIRST);
    let log = TranscriptLog::from_items(&document(), vec![command(2), command(3), last.clone()]);
    let model = Model { call_groups: CallGroups::of(log.groups()), ..Model::default() };
    query.count_held(&log, &model, 0..9);
    assert_eq!(query.counts.total(), 2, "only complete members so far");

    let mut counts = Counts::default();
    counts.add_page(vec![inline(&command(2))]);
    counts.add_page(vec![inline(&command(3)), inline(&last), passage(&last, 0, "hit", 1)]);
    counts.add_page(vec![passage(&last, 600_000, "hit🌱hit", 2)]);
    query.replace_counts(counts, &log, &model);
    query.count_held(&log, &model, 8..9);

    let selected = At { order: last.order, nth: 0 };
    assert_eq!(query.counts.total(), 6);
    assert_eq!(query.counts.place(selected), Some(2));
    assert_eq!(query.counts.previous(Some(selected)).unwrap().order.id.member, 3);
    let target = |nth| query.counts.target(At { nth, ..selected });
    assert!(target(0).unwrap().output.is_none());
    assert_eq!(target(1).unwrap().output.unwrap().range.start, 0);
    assert_eq!(target(2).unwrap().output.unwrap().range.start, 600_000);
    assert_eq!(target(3).unwrap().nth, 1);
    assert!(target(4).is_none());
    let found = query.matches(&last, &model);
    assert_eq!(found.len(), 1, "only the command, even though the preview matches too");
    let (command_hit, _) = locate(&found, target(0).unwrap()).unwrap();
    assert_eq!(command_hit.id, (key_of(&last), find::Part::Command));
    assert_eq!(command_hit.opens, [(ItemKey::Event(Seq::new(9), 2), Fold::Calls), (key_of(&last), Fold::Output)]);

    let mut short = Query::new(Needle::new("i").unwrap(), Seq::FIRST);
    short.count_held(&log, &model, 0..9);
    assert_eq!(short.counts.total(), 5, "three commands plus both occurrences in the loaded preview");
}

#[test]
fn a_late_output_match_is_numbered_within_the_passage_even_after_a_very_long_line() {
    let mut item = with_output();
    let text = format!("hit{}🌱hit", "x".repeat(32_000));
    let hit = passage(&item, 600_000, &text, 2);
    let mut counts = Counts::default();
    counts.add_page(vec![inline(&item), hit]);
    let at = counts.previous(None).unwrap();
    let target = counts.target(at).unwrap();
    let output = target.output.unwrap();
    let part = Part { document: document(), item: item.order.id, field: Field::Output, version: output.version };
    let model = Model { partial_match: Some((part, output.range, text.clone())), ..Model::default() };
    let mut query = Query::new(Needle::new("hit").unwrap(), Seq::FIRST);
    query.replace_counts(counts, &TranscriptLog::from_items(&document(), vec![item.clone()]), &model);

    let found = query.matches(&item, &model);
    let (found, nth) = locate(&found, target).unwrap();

    assert_eq!(found.id, (key_of(&item), find::Part::Output));
    assert_eq!(found.opens, [(key_of(&item), Fold::Output)]);
    let here = Some(Spot { text: found.id.clone(), nth });
    let look = FindLook::new(Some(query.needle), here, Reveal::default(), &look::Colors::dark());
    assert_eq!(look.marks(&found.id, &text).here(), Some(text.len() - 3..text.len()));
    assert!(current_version(&item, &model, target));
    item.reply.as_mut().unwrap().source.seq = Seq::new(51);
    assert!(!current_version(&item, &model, target));

    assert!(item.restore(Field::Output, text));
    let log = TranscriptLog::from_items(&document(), vec![item]);
    assert!(!whole(&log), "an open command can still need passages to reveal a clipped line");
}

#[test]
fn a_waiting_prompt_is_a_palette_destination_but_does_not_count_in_the_chat() {
    let mut prompt = fixtures::item(
        Seq::FIRST,
        Body::UserPrompt { client_msg_id: None, prompt: Prompt::new("the switchyard"), from: PromptFrom::Person },
    );
    prompt.delivery = Delivery::Waiting;
    let log = TranscriptLog::from_items(&document(), vec![prompt.clone()]);
    let model = Model::default();
    let mut query = Query::new(Needle::new("switchyard").unwrap(), Seq::FIRST);

    query.count_held(&log, &model, 0..1);
    let found = found_in_message(&prompt, &model, &TranscriptQuery::new("switchyard").unwrap());

    assert_eq!(query.counts.total(), 0);
    assert_eq!(found[0].id, (key_of(&prompt), find::Part::Prompt));
}

#[test]
fn equal_length_titles_cannot_reuse_old_highlights() {
    let id = (ItemKey::Event(Seq::FIRST, 0), find::Part::Title);
    let here = Some(Spot { text: id.clone(), nth: 0 });
    let look = FindLook::new(Some(Needle::new("search").unwrap()), here, Reveal::default(), &look::Colors::dark());
    assert_eq!(look.marks(&id, "Search").here(), Some(0..6));
    assert!(look.marks(&id, "Layout").is_empty());
}

#[test]
fn the_chosen_mcp_format_replaces_just_this_members_hub_count() {
    use protocol::capability::calls::CallOutput;
    use protocol::capability::calls::output::McpContent;
    use serde_json::json;

    let content = vec![McpContent::Text { text: r#"{"station":4}"#.into() }];
    let output = CallOutput::Mcp { content, structured: Some(json!({"station":4})), summary: None };
    let block = Some(fixtures::typed_result("route", output, false));
    let result = fixtures::item(Seq::FIRST, Body::AgentUser { block });
    let log = TranscriptLog::from_items(&document(), vec![result.clone()]);
    let mut model = Model::default();
    let mut query = Query::new(Needle::new(r#""station":4"#).unwrap(), Seq::FIRST);
    let mut counts = Counts::default();
    counts.add_page(vec![inline(&command(2))]);
    model.folds.choose(key_of(&result), Fold::Structured, false);

    query.replace_counts(counts, &log, &model);
    query.count_held(&log, &model, 0..1);

    assert_eq!(query.counts.rows(), [(0, 1), (8, 1)]);
    model.folds.choose(key_of(&result), Fold::Structured, true);
    query.count_held(&log, &model, 0..1);
    assert_eq!(query.counts.rows(), [(8, 1)]);
}
