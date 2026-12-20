use protocol::link::Link;
use protocol::worker::reads::{
    InvalidSearch, MessageKind, SearchPosition, SearchTranscript, Speaker, TranscriptMatches,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::values::time;

pub(super) fn invalid(search: &SearchTranscript, error: &InvalidSearch) -> Value {
    let field = match error {
        InvalidSearch::Query => "query",
        InvalidSearch::Scope if search.project_id.is_some() => "project",
        InvalidSearch::Scope => "workspace",
        InvalidSearch::Kind => "kind",
        InvalidSearch::From => "from",
        InvalidSearch::Until => "until",
        InvalidSearch::Before => "before",
    };
    json!({"code":"invalid_input","field":field,"message":error.to_string()})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cursor {
    at: String,
    chat: String,
    seq: protocol::model::Seq,
}

impl Cursor {
    pub(super) fn position(self) -> Option<SearchPosition> {
        let Link::Session(chat) = self.chat.parse().ok()? else { return None };
        let at_ms = millis(&self.at)?;
        (time(at_ms) == self.at).then_some(SearchPosition { at_ms, chat, seq: self.seq })
    }
}

pub(super) fn millis(date: &str) -> Option<i64> {
    // Both comparisons (at >= since, at < until) need the first whole millisecond at or after the bound.
    let instant = date.parse::<jiff::Timestamp>().ok()?;
    let ms = instant.as_millisecond();
    Some(ms + i64::from(jiff::Timestamp::from_millisecond(ms).ok()? < instant))
}

pub(super) fn results(page: &TranscriptMatches) -> Option<Value> {
    if page.hits.iter().any(|hit| hit.kind == MessageKind::Unknown || hit.from == Speaker::Unknown) {
        return None;
    }
    let groups = page.hits.iter().enumerate().map(|(i, hit)| {
        let pos = &hit.position;
        let chat = Link::Session(pos.chat.clone()).to_string();
        let at = time(pos.at_ms);
        let mut item = json!({
            "workspace":Link::Workspace(hit.workspace.clone()).to_string(),
            "chat":chat, "at":at, "kind":hit.kind, "from":hit.from, "snippet":hit.snippet,
            "get_transcript_before":hit.context_before
        });
        if let Some(project) = &hit.project {
            item["project_name"] = json!(project.name);
            item["project"] = json!(Link::Project(project.id.clone()).to_string());
        }
        let next =
            (page.earlier || i + 1 < page.hits.len()).then(|| json!({"before":{"chat":chat,"at":at,"seq":pos.seq}}));
        ([item], next)
    });
    Some(super::pages::page(json!({}), |b| &mut b["hits"], groups))
}
