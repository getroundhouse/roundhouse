use protocol::link::Link;
use protocol::model::Seq;
use protocol::prompt::PromptFrom;
use protocol::worker::reads::{PartContent, PartRead, TARGET_ANSWER_BYTES, TranscriptRead, TurnRead};
use serde_json::{Value, json};

use super::values::{optional, sender, shorten, size, time};

/// The agent cannot safely advance past a part the server cannot describe.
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
    let mut body = optional(json!({
        "end":t.end, "ended_at":t.ended_at_ms.map(time), "get_transcript_before":t.context_before
    }));
    body["parts"] = Value::Array(t.parts.iter().map(part).collect());
    body
}

fn part(p: &PartRead) -> Value {
    let mut item = match &p.content {
        PartContent::Prompt { from, text, files } => {
            let mut item = optional(json!({"kind":"prompt","from":sender(from),"text":text,"files":files}));
            match from {
                PromptFrom::QuestionReply { question_id, .. } => item["question_id"] = json!(question_id),
                PromptFrom::ProposalResponse { proposal, revision, .. } => {
                    item["proposal"] = json!(Link::Proposal(proposal.clone()).to_string());
                    item["revision"] = json!(revision);
                }
                PromptFrom::Follow { .. } => {
                    if let Some(event) = protocol::worker::reads::follow_prompt(from) {
                        item = event;
                        item["kind"] = json!("prompt");
                    }
                }
                PromptFrom::Session { .. } | PromptFrom::Person | PromptFrom::FreshContext | PromptFrom::Unknown => {}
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
