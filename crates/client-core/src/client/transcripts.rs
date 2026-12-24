//! A preview uses the spelling, scope and time boundary of the search that selected it.

use protocol::client::log::{Exchange, TranscriptGroup};
use protocol::client::transcripts::{PreviewOutcome, Search, SearchOutcome, Spelling, TranscriptsClient};
use protocol::client::{ApiError, ErrorCode};
use protocol::find::NeedleError;
use protocol::find::transcript::TranscriptQuery;
use rrpc::{Error, Query};

use crate::ClientError;

#[derive(Debug)]
pub struct Matches {
    pub query: TranscriptQuery,
    search: Search,
    pub groups: Vec<TranscriptGroup>,
    mode: Spelling,
}

impl Matches {
    pub fn new(search: Search, result: SearchOutcome) -> crate::Result<Self> {
        let (mode, groups) = match result {
            SearchOutcome::Invalid(error) => return Err(invalid(error)),
            SearchOutcome::Found { groups, .. } if groups.iter().any(|g| g.count == 0) => {
                return Err(Error::Malformed.into());
            }
            SearchOutcome::Found { mode, groups } => (mode, groups),
        };
        let query = mode.parse(&search.query).map_err(invalid)?;
        Ok(Self { query, search, groups, mode })
    }

    pub fn preview(&self, client: &TranscriptsClient, index: usize, offset: u64) -> Option<Query<PreviewOutcome>> {
        let group = self.groups.get(index)?;
        Some(client.preview(self.search.clone(), self.mode, group.workspace.clone(), group.newest_ms, offset))
    }

    /// Recount up to the original newest match. A removed message can leave the selected offset out of range.
    pub fn apply(&mut self, index: usize, offset: u64, result: PreviewOutcome) -> crate::Result<Option<Exchange>> {
        let (exchange, count) = match result {
            PreviewOutcome::Found { exchange, count } => (Some(exchange), count),
            PreviewOutcome::OutOfRange { count } => (None, count),
            PreviewOutcome::Invalid(error) => return Err(invalid(error)),
        };
        if exchange.is_some() != (offset < count) {
            return Err(Error::Malformed.into());
        }
        self.groups.get_mut(index).ok_or(Error::Malformed)?.count = count;
        Ok(exchange)
    }
}

fn invalid(error: NeedleError) -> ClientError {
    ApiError::new(ErrorCode::InvalidRequest, error.to_string()).into()
}

#[cfg(test)]
mod tests {
    use protocol::model::{Place, Seq};

    use super::*;

    fn group(name: &str, count: u64) -> TranscriptGroup {
        TranscriptGroup { workspace: name.into(), count, newest_ms: 8 }
    }

    fn exchange(chat: &str) -> Exchange {
        Exchange {
            chat: chat.into(),
            seq: Seq::FIRST,
            place: Place::FIRST,
            at_ms: 8,
            prompt: Some("plan".into()),
            from_agent: false,
            reply: None,
            matched_reply: false,
        }
    }

    #[test]
    fn a_preview_recounts_only_its_workspace_and_inconsistent_counts_never_replace_it() {
        let search = Search { query: "plan".into(), scope: protocol::client::log::TranscriptScope::default() };
        let list = |count| {
            Matches::new(
                search.clone(),
                SearchOutcome::Found { mode: Spelling::AsTyped, groups: vec![group("oak", 2), group("elm", count)] },
            )
        };
        assert!(matches!(list(0), Err(ClientError::Rpc(Error::Malformed))));
        let mut found = list(3).unwrap();
        assert_eq!(found.apply(1, 2, PreviewOutcome::OutOfRange { count: 2 }).unwrap(), None);
        let hit = PreviewOutcome::Found { exchange: exchange("new"), count: 5 };
        assert_eq!(found.apply(0, 1, hit).unwrap(), Some(exchange("new")));
        for wrong in
            [PreviewOutcome::Found { exchange: exchange("past"), count: 1 }, PreviewOutcome::OutOfRange { count: 2 }]
        {
            assert!(matches!(found.apply(0, 1, wrong), Err(ClientError::Rpc(Error::Malformed))));
        }
        assert_eq!(found.groups.iter().map(|g| g.count).collect::<Vec<_>>(), [5, 2]);
    }
}
