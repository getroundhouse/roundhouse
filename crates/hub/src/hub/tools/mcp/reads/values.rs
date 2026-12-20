use protocol::link::Link;
use protocol::model::StartedBy;
use protocol::prompt::PromptFrom;
use protocol::worker::reads::TARGET_ANSWER_BYTES;
use serde_json::{Value, json};

pub(super) use crate::hub::tools::mcp::values::{optional, time};

pub(super) fn starter(s: &StartedBy) -> String {
    match s {
        StartedBy::Person => "person".into(),
        StartedBy::Session { session_id, .. } => Link::Session(session_id.clone()).to_string(),
        StartedBy::Unknown => "unknown".into(),
    }
}

pub(super) fn sender(from: &PromptFrom) -> String {
    match from {
        PromptFrom::Session { session } | PromptFrom::ProposalResponse { by: Some(session), .. } => {
            Link::Session(session.clone()).to_string()
        }
        PromptFrom::Follow { .. } | PromptFrom::ProposalResponse { .. } | PromptFrom::FreshContext => {
            "roundhouse".into()
        }
        PromptFrom::QuestionReply { reply, .. } => {
            reply.by.as_ref().map_or_else(|| "person".to_owned(), |id| Link::Session(id.clone()).to_string())
        }
        PromptFrom::Person => "person".into(),
        PromptFrom::Unknown => "unknown".into(),
    }
}

pub(super) fn size(value: &Value) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |b| b.len())
}

/// Budget the JSON string including escapes. Keep the start of a prompt and the end of a reply.
pub(super) fn shorten(record: &mut Value, key: &str, budget: usize, suffix: bool) {
    shorten_with_omissions(record, key, budget, suffix, 0);
}

pub(super) fn shorten_with_omissions(record: &mut Value, key: &str, budget: usize, suffix: bool, omitted: usize) {
    let Some(text) = record[key].as_str() else { return };
    let total = text.chars().count() + omitted;
    let mut best = 0;
    let mut limit = total.min(TARGET_ANSWER_BYTES) + 1;
    while best + 1 < limit {
        let n = best + (limit - best) / 2;
        let cut = piece(text, n, suffix);
        // The object already includes the empty string. Include the comma and omission field.
        if size(&json!(cut)) - 2 + ",\"omitted_chars\":".len() + (total - n).to_string().len() <= budget {
            best = n;
        } else {
            limit = n;
        }
    }
    if best < total {
        record[key] = json!(piece(text, best, suffix));
        record["omitted_chars"] = json!(total - best);
    }
}

pub(super) fn piece(text: &str, n: usize, suffix: bool) -> &str {
    if suffix {
        text.char_indices().rev().nth(n).map_or(text, |(i, c)| &text[i + c.len_utf8()..])
    } else {
        text.char_indices().nth(n).map_or(text, |(i, _)| &text[..i])
    }
}

pub(super) fn cap(record: &mut Value, key: &str, limit: usize) {
    if let Some(s) = record[key].as_str()
        && let Some((i, _)) = s.char_indices().nth(limit)
    {
        let omitted = s[i..].chars().count();
        record[key] = json!(&s[..i]);
        record["omitted_chars"] = json!(omitted);
    }
}
