//! A preview uses the spelling, scope and time boundary of the search that selected it.

use protocol::client::log::TranscriptGroup;
use protocol::client::transcripts::{PreviewOutcome, Search, SearchOutcome, Spelling, TranscriptsClient};
use protocol::find::NeedleError;
use protocol::find::transcript::TranscriptQuery;
use rrpc::{Error, Query};

#[derive(Debug)]
pub struct Matches {
    pub query: TranscriptQuery,
    search: Search,
    groups: Vec<TranscriptGroup>,
    mode: Spelling,
}

impl Matches {
    pub fn new(search: Search, result: SearchOutcome) -> rrpc::Result<Result<Self, NeedleError>> {
        let (mode, groups) = match result {
            SearchOutcome::Invalid(error) => return Ok(Err(error)),
            SearchOutcome::Found { mode, groups } => (mode, groups),
        };
        if groups.iter().any(|g| g.count == 0) {
            return Err(Error::Malformed);
        }
        groups.iter().map(|g| g.count).try_fold(0u64, u64::checked_add).ok_or(Error::Malformed)?;
        let query = mode.parse(&search.query).map_err(|_| Error::Malformed)?;
        Ok(Ok(Self { query, search, groups, mode }))
    }

    pub fn groups(&self) -> &[TranscriptGroup] {
        &self.groups
    }

    pub fn retain_groups(&mut self, keep: impl FnMut(&TranscriptGroup) -> bool) {
        self.groups.retain(keep);
    }

    pub fn preview(&self, client: &TranscriptsClient, index: usize, offset: u64) -> Option<Query<PreviewOutcome>> {
        let group = self.groups.get(index)?;
        Some(client.preview(self.search.clone(), self.mode, group.workspace.clone(), group.newest_ms, offset))
    }

    /// Recount up to the original newest match. A removed message can leave the selected offset out of range.
    pub fn apply(&mut self, index: usize, offset: u64, result: PreviewOutcome) -> rrpc::Result<PreviewOutcome> {
        let count = match &result {
            PreviewOutcome::Found { count, .. } | PreviewOutcome::OutOfRange { count } => *count,
            PreviewOutcome::Invalid(_) => return Ok(result),
        };
        if matches!(result, PreviewOutcome::Found { .. }) != (offset < count) {
            return Err(Error::Malformed);
        }
        let total: u64 = self.groups.iter().map(|g| g.count).sum();
        let group = self.groups.get_mut(index).ok_or(Error::Malformed)?;
        (total - group.count).checked_add(count).ok_or(Error::Malformed)?;
        group.count = count;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::log::Exchange;
    use protocol::model::{Place, Seq};

    use super::*;

    fn group(name: &str, count: u64) -> TranscriptGroup {
        TranscriptGroup { workspace: name.into(), count, newest_ms: 8 }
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
        for count in [0, u64::MAX] {
            assert!(matches!(list(count), Err(Error::Malformed)));
        }
        let mut found = list(3).unwrap().unwrap();
        let exchange = Exchange {
            chat: "new".into(),
            seq: Seq::FIRST,
            place: Place::FIRST,
            at_ms: 8,
            prompt: Some("plan".into()),
            from_agent: false,
            reply: None,
            matched_reply: false,
        };

        assert_eq!(
            found.apply(1, 2, PreviewOutcome::OutOfRange { count: 2 }),
            Ok(PreviewOutcome::OutOfRange { count: 2 })
        );
        let hit = PreviewOutcome::Found { exchange: exchange.clone(), count: 5 };
        assert_eq!(found.apply(0, 1, hit), Ok(PreviewOutcome::Found { exchange: exchange.clone(), count: 5 }));
        for wrong in [
            PreviewOutcome::Found { exchange: exchange.clone(), count: 1 },
            PreviewOutcome::Found { exchange, count: u64::MAX },
            PreviewOutcome::OutOfRange { count: 2 },
        ] {
            assert_eq!(found.apply(0, 1, wrong), Err(Error::Malformed));
        }
        assert_eq!(
            found.apply(0, 1, PreviewOutcome::Invalid(NeedleError::TooLong)),
            Ok(PreviewOutcome::Invalid(NeedleError::TooLong))
        );
        assert_eq!(found.groups.iter().map(|g| g.count).collect::<Vec<_>>(), [5, 2]);
        assert!(matches!(
            Matches::new(search, SearchOutcome::Invalid(NeedleError::Empty)),
            Ok(Err(NeedleError::Empty))
        ));
    }
}
