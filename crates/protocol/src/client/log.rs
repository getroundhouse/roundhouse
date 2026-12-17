use serde::{Deserialize, Serialize};

use crate::event::SessionEvent;
use crate::find::transcript::TranscriptMode;
use crate::model::{ArchiveFilter, CompactionLine, Place, ProjectId, PromptLine, Seq, SessionId, SubagentId};

/// Returns at least one event if any exist, and stops at `limit` events or about `max_bytes`, as [`ReadLimit`] says.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionRead {
    pub id: SessionId,
    pub from_seq: Seq,
    pub limit: u32,
    pub max_bytes: Option<u64>,
    #[serde(default)]
    pub include_raw: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Events {
    pub events: Vec<SessionEvent>,
    pub last_seq: Seq,
}

/// How much a read of a log sends: at most `events`, and none after the one that brings their size in the log to
/// `bytes`, so it sends at least one, however large.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadLimit {
    pub events: u32,
    pub bytes: u64,
}

impl ReadLimit {
    /// The limit on bytes for a read that names none.
    pub const BYTES: u64 = 4 * 1024 * 1024;
    /// The most events a read sends, whatever it asks for.
    pub const MOST_EVENTS: u32 = 2000;

    pub fn asked(limit: u32, max_bytes: Option<u64>) -> Self {
        ReadLimit { events: limit.clamp(1, Self::MOST_EVENTS), bytes: max_bytes.unwrap_or(Self::BYTES) }
    }

    /// It reads none of `sized` after the last it sends, and one it can't read fails it.
    pub fn cut<T, E>(self, sized: impl IntoIterator<Item = Result<(T, u64), E>>) -> Result<Vec<T>, E> {
        let (mut sent, mut bytes) = (Vec::new(), 0);
        for event in sized.into_iter().take(usize::try_from(self.events).unwrap_or(usize::MAX)) {
            let (event, size) = event?;
            sent.push(event);
            bytes += size;
            if bytes >= self.bytes {
                break;
            }
        }
        Ok(sent)
    }
}

/// The agent's own events, or those of `subagent`, up to the same [`ReadLimit`] as [`SessionRead`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionReadPlaces {
    pub id: SessionId,
    pub subagent: Option<SubagentId>,
    pub from_place: Place,
    pub limit: u32,
    pub max_bytes: Option<u64>,
    #[serde(default)]
    pub include_raw: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlacedEvents {
    pub events: Vec<SessionEvent>,
    /// 0 when there are none.
    pub last_place: Place,
}

/// Oldest first, each as one line.
/// Goes at client protocol 8. Clients on 6 list prompts and compactions separately.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionPromptList {
    pub id: SessionId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Prompts {
    pub prompts: Vec<PromptLine>,
}

/// One line per compaction of the main conversation, oldest first.
/// Goes at client protocol 8. Clients on 6 list compactions separately.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionCompactionList {
    pub id: SessionId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Compactions {
    pub compactions: Vec<CompactionLine>,
}

/// Finds `query` in the log of a chat or one of its subagents, as [`crate::find::Needle::is_in_event`] matches it. An
/// empty query, or one longer than [`crate::find::Needle::MOST_CHARS`], is refused as invalid.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionFind {
    pub id: SessionId,
    pub subagent: Option<SubagentId>,
    pub query: String,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct TranscriptScope {
    #[n(1)]
    pub project_id: Option<ProjectId>,
    #[n(2)]
    pub archive: ArchiveFilter,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TranscriptSearch {
    pub query: String,
    /// Goes at client protocol 8. Make this required once every client sends its filters.
    pub scope: Option<TranscriptScope>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TranscriptGroups {
    #[serde(default)]
    pub mode: TranscriptMode,
    /// Active workspaces first, then archived. Within each set the newest match breaks ties in relevance.
    pub groups: Vec<TranscriptGroup>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TranscriptGroup {
    #[n(1)]
    pub workspace: crate::model::WorkspaceId,
    #[n(2)]
    pub count: u64,
    #[n(3)]
    pub newest_ms: i64,
}

/// Count messages in order of relevance within this workspace, newest first on ties, starting at zero.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TranscriptPreview {
    pub query: String,
    #[serde(default)]
    pub mode: TranscriptMode,
    pub workspace: crate::model::WorkspaceId,
    pub newest_ms: i64,
    pub offset: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    /// A prompt can have been dropped since the search.
    pub exchange: Option<Exchange>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Exchange {
    #[n(1)]
    pub chat: SessionId,
    /// The prompt or assistant event to show. A prompt keeps its identity when the agent takes it.
    #[n(2)]
    pub seq: Seq,
    /// Where to load that event. A queued prompt can be drawn on a different page.
    #[n(3)]
    pub place: Place,
    #[n(4)]
    pub at_ms: i64,
    #[n(5)]
    pub prompt: Option<String>,
    #[n(6)]
    pub from_agent: bool,
    #[n(7)]
    pub reply: Option<String>,
    #[n(8)]
    pub matched_reply: bool,
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use super::ReadLimit;

    #[test]
    fn transcript_messages_without_filters_or_a_spelling_mode_use_literal_search() {
        use super::{TranscriptGroups, TranscriptMode, TranscriptPreview, TranscriptSearch};
        let ask: TranscriptSearch = serde_json::from_str(r#"{"query":"MCP hub"}"#).unwrap();
        assert!(ask.scope.is_none());
        let results: TranscriptGroups = serde_json::from_str(r#"{"groups":[]}"#).unwrap();
        let preview: TranscriptPreview =
            serde_json::from_str(r#"{"query":"MCP hub","workspace":"oak","newest_ms":1,"offset":0}"#).unwrap();
        assert_eq!(results.mode, TranscriptMode::Literal);
        assert_eq!(preview.mode, results.mode);
        let query = preview.mode.parse(&preview.query).unwrap();
        assert!(query.in_message("MCP hub").is_some());
        assert!(query.in_message("hub MCP").is_none());
        assert!(query.in_message("MPC hub").is_none());
    }

    fn sent(limit: ReadLimit, sizes: &[u64]) -> Vec<usize> {
        let Ok(sent) = limit.cut(sizes.iter().copied().enumerate().map(Ok::<_, Infallible>));
        sent
    }

    #[test]
    fn a_read_is_sent_at_least_one_event_and_at_most_as_many_as_the_hub_sends() {
        assert_eq!(ReadLimit::asked(0, None), ReadLimit { events: 1, bytes: ReadLimit::BYTES });
        assert_eq!(ReadLimit::asked(u32::MAX, Some(7)), ReadLimit { events: ReadLimit::MOST_EVENTS, bytes: 7 });
        assert_eq!(ReadLimit::asked(30, Some(0)).events, 30);
    }

    #[test]
    fn a_read_stops_after_the_event_that_brings_it_to_its_bytes_or_at_its_count() {
        let limit = |events, bytes| ReadLimit { events, bytes };

        assert_eq!(sent(limit(10, 10), &[4, 5, 1, 1]), [0, 1, 2], "the third brings it to 10");
        assert_eq!(sent(limit(10, 10), &[4, 5]), [0, 1], "it never got there");
        assert_eq!(sent(limit(10, 0), &[40, 1]), [0], "one, however large");
        assert_eq!(sent(limit(2, u64::MAX), &[1, 1, 1]), [0, 1]);
        assert_eq!(sent(limit(10, 10), &[]), [] as [usize; 0]);
    }

    #[test]
    fn a_read_fails_at_an_event_it_cant_read_and_reads_none_after_what_it_sends() {
        let mut read = 0;
        let sized = [Ok((0, 5)), Ok((1, 5)), Err("unread")].into_iter().inspect(|_| read += 1);

        assert_eq!(ReadLimit { events: 10, bytes: 10 }.cut(sized), Ok(vec![0, 1]));
        assert_eq!(read, 2, "the third was never read");
        let failing = [Ok((0, 1)), Err("broken")];
        assert_eq!(ReadLimit { events: 10, bytes: 10 }.cut(failing), Err("broken"));
    }
}
