//! The palette reads complete workspace groups and asks for one exchange at a time.

use std::time::Duration;

use super::log::{Exchange, TranscriptGroup, TranscriptScope};
use crate::client_to_hub::RPC_TIMEOUT;
use crate::find::NeedleError;
use crate::find::transcript::TranscriptMode;

// A short term can scan both prompts and replies across the hub. Preview scans only one workspace.
pub const SEARCH_TIMEOUT: Duration = Duration::from_secs(5);

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spelling {
    #[n(1)]
    AsTyped,
    #[n(2)]
    AllowTypos,
}

impl From<Spelling> for TranscriptMode {
    fn from(mode: Spelling) -> Self {
        match mode {
            Spelling::AsTyped => Self::AsTyped,
            Spelling::AllowTypos => Self::AllowTypos,
        }
    }
}

#[rrpc::message(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchRef(pub [u8; 32]);

#[rrpc::message(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Boundary(pub [u8; 32]);

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    #[n(1)]
    pub query: String,
    #[n(2)]
    pub scope: TranscriptScope,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    #[n(1)]
    pub summary: TranscriptGroup,
    /// Valid only for the same caller, search, spelling mode and ordered messages.
    #[n(2)]
    pub matches: MatchRef,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    #[n(1)]
    pub start: u32,
    #[n(2)]
    pub boundary: Boundary,
}

#[must_use]
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum SearchOutcome {
    #[n(1)]
    Found {
        #[n(1)]
        mode: Spelling,
        #[n(2)]
        groups: Vec<Group>,
        #[n(3)]
        next: Option<Cursor>,
    },
    #[n(2)]
    Invalid(#[n(1)] NeedleError),
    #[n(3)]
    CursorExpired,
}

#[must_use]
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum PreviewOutcome {
    #[n(1)]
    Found(#[n(1)] Exchange),
    #[n(2)]
    MatchesExpired,
    #[n(3)]
    OutOfRange,
    #[n(4)]
    Invalid(#[n(1)] NeedleError),
}

#[rrpc::service]
pub trait Transcripts {
    /// Keep all pages at one boundary, including the decision to check spelling.
    #[rpc(timeout = SEARCH_TIMEOUT, retry = safe)]
    fn search(search: Search, cursor: Option<Cursor>) -> Query<SearchOutcome>;

    /// Zero selects the best match. Newer messages win ties, then higher chat IDs and sequences.
    #[rpc(timeout = RPC_TIMEOUT, retry = safe)]
    fn preview(search: Search, mode: Spelling, group: Group, offset: u64) -> Query<PreviewOutcome>;
}
