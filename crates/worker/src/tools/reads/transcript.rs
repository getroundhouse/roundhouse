use protocol::link::Link;
use protocol::model::{FollowNews, Seq};
use protocol::prompt::PromptFrom;
use protocol::worker::reads::{PartContent, PartRead, TARGET_ANSWER_BYTES, TranscriptRead, TurnRead};
use serde_json::{Value, json};

use super::values::{optional, sender, setup, shorten, size, time};

/// An older worker cannot describe a part it does not recognize or safely advance past it.
pub(super) fn transcript(read: TranscriptRead) -> Option<Value> {
    if read.turns.iter().flat_map(|t| &t.parts).any(|p| matches!(p.content, PartContent::Unknown)) {
        return None;
    }
    let header = optional(json!({"chat":Link::Session(read.chat).to_string(), "title":read.title}));
    let turns = read.turns.iter().map(|t| {
        let first = t.parts.first().map(|p| p.seq).or(t.end_seq);
        (turn(t), first)
    });
    let body = newest(header, |b| &mut b["turns"], turns, read.earlier);
    let Some(last) = read.turns.last() else { return Some(body) };
    if size(&body) <= TARGET_ANSWER_BYTES || last.parts.is_empty() {
        return Some(body);
    }

    // One turn alone exceeds the target. Page its parts before shortening an individual part.
    let parts = last.parts.iter().map(|p| (part(p), Some(p.seq)));
    let earlier = read.earlier || read.turns.len() > 1;
    let mut single = newest(body, |b| &mut b["turns"][0]["parts"], parts, earlier);
    let bytes = size(&single);
    let part = &mut single["turns"][0]["parts"][0];
    if bytes > TARGET_ANSWER_BYTES
        && let Some(text) = part.get("text")
    {
        let budget = TARGET_ANSWER_BYTES.saturating_sub(bytes - size(text) + 2);
        shorten(part, "text", budget, part["kind"] != "prompt");
    }
    Some(single)
}

/// Select from the newest end, present in conversation order. Each row carries the position
/// immediately before it, even when its turn has an end and no text.
fn newest(
    mut header: Value,
    field: fn(&mut Value) -> &mut Value,
    rows: impl DoubleEndedIterator<Item = (Value, Option<Seq>)> + ExactSizeIterator,
    earlier: bool,
) -> Value {
    if let Some(map) = header.as_object_mut() {
        map.remove("before");
    }
    let groups = rows.enumerate().rev().map(|(i, (row, seq))| {
        let before = seq.filter(|_| earlier || i > 0).map(|s| json!({"before":s}));
        ([row], before)
    });
    let mut body = super::pages::page(header, field, groups);
    if let Some(rows) = field(&mut body).as_array_mut() {
        rows.reverse();
    }
    body
}

fn turn(t: &TurnRead) -> Value {
    let mut body = optional(json!({"end":t.end,"ended_at":t.ended_at_ms.map(time)}));
    body["parts"] = Value::Array(t.parts.iter().map(part).collect());
    body
}

fn part(p: &PartRead) -> Value {
    let mut item = match &p.content {
        PartContent::Prompt { from, text, files } => {
            let mut item = optional(json!({"kind":"prompt","from":sender(from),"text":text,"files":files}));
            match from {
                PromptFrom::ProposalResponse { proposal, revision } => {
                    item["proposal"] = json!(Link::Proposal(proposal.clone()).to_string());
                    item["revision"] = json!(revision);
                }
                PromptFrom::Follow { follow, news } => {
                    if let Some(ended) = news.ends_it() {
                        item = follow_news(news);
                        item["kind"] = json!("prompt");
                        item["from"] = json!("roundhouse");
                        item["follow"] = json!(Link::Follow(follow.clone()).to_string());
                        item["ended"] = json!(ended);
                    }
                }
                PromptFrom::Session { .. } | PromptFrom::Person | PromptFrom::Unknown => {}
            }
            item
        }
        PartContent::OwnTurn { .. }
        | PartContent::Passage { .. }
        | PartContent::Reply { .. }
        | PartContent::TurnError { .. }
        | PartContent::RequestFailed { .. }
        | PartContent::Unknown => optional(json!(p.content)),
    };
    item["at"] = json!(time(p.at_ms));
    item
}

fn follow_news(news: &FollowNews) -> Value {
    let mut item = json!(news);
    if let Some(id) = item["workspace"].as_str() {
        item["workspace"] = json!(Link::Workspace(id.into()).to_string());
    }
    if let Some(map) = item.as_object_mut()
        && let Some(Value::String(id)) = map.remove("session")
    {
        item["chat"] = json!(Link::Session(id.into()).to_string());
    }
    if let FollowNews::PromptTaken { setup: status, .. } = news {
        item["setup"] = setup(*status);
    }
    item
}
