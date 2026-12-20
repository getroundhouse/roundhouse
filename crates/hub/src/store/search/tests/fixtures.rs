use std::time::Instant;

use protocol::client::log::{Exchange, TranscriptGroup, TranscriptScope};
use protocol::client::transcripts::{PreviewOutcome, SEARCH_TIMEOUT, Search, SearchOutcome, Spelling};
use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures;
use protocol::worker::reads::{SearchTranscript, TranscriptMatches};
use serde_json::json;

use crate::store::Store;

pub(super) fn query(text: &str) -> SearchTranscript {
    serde_json::from_value(json!({"query":text})).unwrap()
}

pub(super) fn find(store: &Store, ask: &SearchTranscript) -> TranscriptMatches {
    store.search_transcript(ask, &ask.needle().unwrap()).unwrap()
}

pub(super) fn reply(text: &str) -> EventBody {
    let mut ended = fixtures::turn_ended(TurnOutcome::Success);
    if let EventBody::TurnEnded { result, .. } = &mut ended {
        *result = Some(text.into());
    }
    ended
}

pub(super) fn search(query: &str) -> Search {
    Search { query: query.to_owned(), scope: TranscriptScope::default() }
}

pub(super) fn groups(store: &Store, search: &Search) -> (Spelling, Vec<TranscriptGroup>) {
    let found = store.search_groups(search, Instant::now() + SEARCH_TIMEOUT, 4096).unwrap();
    let SearchOutcome::Found { mode, groups } = found else { panic!("{found:?}") };
    (mode, groups)
}

pub(super) fn preview(
    store: &Store,
    search: &Search,
    mode: Spelling,
    group: &TranscriptGroup,
    offset: u64,
) -> PreviewOutcome {
    let target = (&group.workspace, group.newest_ms);
    store.preview_match(search, mode, target, offset, Instant::now() + SEARCH_TIMEOUT).unwrap()
}

pub(super) fn shown(outcome: PreviewOutcome) -> (Exchange, u64) {
    let PreviewOutcome::Found { exchange, count } = outcome else { panic!("{outcome:?}") };
    (exchange, count)
}
