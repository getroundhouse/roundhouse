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
