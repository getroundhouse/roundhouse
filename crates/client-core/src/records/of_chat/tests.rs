use std::sync::Arc;

use protocol::model::{Ending, Proposal, Record, ReplyHeard, Rev, SettledBy, Subagent, SubagentStatus};

use super::{ByChat, subagent_named};
use crate::records::{HubRecords, Snapshot};

type Subagents = ByChat<Subagent>;

fn subagent(chat: &str, call: &str, started_at_ms: i64, rev: u64) -> Subagent {
    Subagent { chat_id: chat.into(), started_at_ms, rev: Rev::new(rev), ..protocol::fixtures::subagent(call) }
}

fn calls(subagents: &Subagents, chat: &str) -> Vec<String> {
    let shown = Snapshot { subagents: subagents.listed(), ..Snapshot::default() };
    shown.subagents(&chat.into()).iter().map(|subagent| subagent.call.to_string()).collect()
}

fn shown(subagents: &Subagents, chat: &str, call: &str) -> Option<Subagent> {
    let shown = Snapshot { subagents: subagents.listed(), ..Snapshot::default() };
    shown.subagent(&chat.into(), &call.into()).map(|subagent| Subagent::clone(subagent))
}

#[test]
fn a_list_and_the_feed_keep_whichever_copy_is_newer_whatever_order_they_come_in() {
    let mut subagents = Subagents::default();
    let mut finished = subagent("s", "a", 1, 9);
    finished.status = SubagentStatus::Finished;

    assert!(subagents.apply(finished.clone()));
    let list = [subagent("s", "a", 1, 4), subagent("s", "b", 0, 5)];
    assert!(subagents.apply_list(&"s".into(), &list, Rev::new(5)), "b is new");
    assert!(!subagents.apply(subagent("s", "a", 1, 8)), "older than the one held");

    assert_eq!(shown(&subagents, "s", "a"), Some(finished));
    assert_eq!(calls(&subagents, "s"), ["b", "a"], "in the order they started");
}

#[test]
fn a_chats_list_and_removals_keep_the_rule_every_level_keeps() {
    let mut subagents = Subagents::default();
    subagents.apply(subagent("s", "a", 1, 5));
    subagents.apply(subagent("s", "c", 3, 8));

    assert!(subagents.apply_list(&"s".into(), &[subagent("s", "b", 2, 6)], Rev::new(7)));

    assert_eq!(calls(&subagents, "s"), ["b", "c"], "a is gone, and c came after the list");
    assert!(!subagents.apply(subagent("s", "a", 1, 6)), "older than the list, which lacks it");
    assert!(subagents.remove(&"s".into(), subagent("s", "c", 3, 8).id.clone(), Rev::new(9)));
    assert!(!subagents.apply(subagent("s", "c", 3, 8)), "older than its removal");
    assert_eq!(calls(&subagents, "s"), ["b"]);
}

#[test]
fn a_chat_is_let_go_of_once_nothing_follows_it() {
    let mut held = HubRecords::default();
    let id = protocol::model::ChatId::from("s");
    let listed = Arc::new(protocol::client::related_records::Snapshot {
        chat_id: id.clone(),
        rev: Rev::new(5),
        subagents: vec![subagent("s", "a", 1, 5)],
        proposals: vec![proposal("s", "p", 1, 5)],
        starts: vec![],
        open_questions: vec![],
        replies_heard: vec![],
        observations: vec![],
    });
    assert!(!held.related(&listed));
    held.want_chat(&id);
    held.want_chat(&id);
    assert!(held.related(&listed));
    assert!(!held.related(&listed));
    assert!(!held.apply_record(Record::Subagent(subagent("t", "b", 1, 7))));
    assert!(!held.forget_chat(&id));
    assert_eq!(calls(&held.subagents, "s"), ["a"]);
    assert_eq!(held.snapshot().proposals(&id).len(), 1);
    assert!(held.apply_record(Record::Proposal(proposal("s", "p", 1, 9))));
    held.connected_again();
    assert!(held.related(&listed));
    assert_eq!(held.snapshot().proposals(&id)[0].rev, Rev::new(5));
    assert!(held.forget_chat(&id));
    assert!(calls(&held.subagents, "s").is_empty());
    assert!(held.snapshot().proposals(&id).is_empty());
    assert!(!held.apply_record(Record::Subagent(subagent("s", "a", 1, 6))));
    assert!(!held.related(&listed));
}

/// A name finds a subagent by its ID first, since that's what a subagent's events name.
#[test]
fn a_subagent_is_named_by_its_id_or_else_by_its_call() {
    let named = |id: &str, call: &str| Arc::new(Subagent { id: id.into(), ..subagent("s", call, 1, 1) });
    let subagents = [named("task_1", "toolu_1"), named("toolu_2", "toolu_3"), named("task_2", "toolu_2")];
    let found = |name: &str| subagent_named(&subagents, &name.into()).map(|subagent| subagent.id.to_string());

    assert_eq!(found("task_1").as_deref(), Some("task_1"));
    assert_eq!(found("toolu_1").as_deref(), Some("task_1"), "by its call");
    assert_eq!(found("toolu_2").as_deref(), Some("toolu_2"), "by its ID first");
    assert_eq!(found("toolu_9"), None);
}

fn proposal(chat: &str, id: &str, created_at_ms: i64, rev: u64) -> Proposal {
    Proposal { chat_id: chat.into(), created_at_ms, rev: Rev::new(rev), ..protocol::fixtures::proposal(id) }
}

#[test]
fn a_chats_proposals_are_kept_as_its_subagents_are_in_the_order_they_were_made() {
    let mut held = HubRecords::default();
    held.want_chat(&"s".into());
    let mut retitled = proposal("s", "p", 2, 9);
    retitled.current.proposed.title = "Search, again".into();

    assert!(held.apply_record(Record::Proposal(retitled.clone())));
    let list = [proposal("s", "p", 2, 4), proposal("s", "q", 1, 5)];
    assert!(held.proposals.apply_list(&"s".into(), &list, Rev::new(5)), "q is new");
    assert!(!held.apply_record(Record::Proposal(proposal("t", "r", 1, 6))), "another chat");

    let shown = held.snapshot();
    let ids: Vec<_> = shown.proposals(&"s".into()).iter().map(|proposal| proposal.id.to_string()).collect();
    assert_eq!(ids, ["q", "p"]);
    assert_eq!(shown.proposal(&"s".into(), &"p".into()).map(|p| Proposal::clone(p)), Some(retitled));
}

#[test]
fn how_a_chats_replies_were_heard_is_kept_as_its_proposals_are_and_found_by_reply() {
    let heard = |chat: &str, message: &str, ending, rev| ReplyHeard {
        chat_id: chat.into(),
        message: message.into(),
        ending,
        settled_by: SettledBy::Device,
        rev: Rev::new(rev),
    };
    let mut held = HubRecords::default();
    held.want_chat(&"s".into());

    assert!(held.replies_heard.apply_list(&"s".into(), &[heard("s", "m1", Ending::NotReadOut, 4)], Rev::new(4)));
    assert!(held.apply_record(Record::ReplyHeard(heard("s", "m2", Ending::ToTheEnd, 5))));
    assert!(!held.apply_record(Record::ReplyHeard(heard("t", "m3", Ending::ToTheEnd, 6))), "another chat");

    let shown = held.snapshot();
    let found = |message: &str| shown.reply_heard(&"s".into(), &message.into()).map(|heard| heard.ending);
    assert_eq!((found("m1"), found("m2"), found("m3")), (Some(Ending::NotReadOut), Some(Ending::ToTheEnd), None));
}
