use super::{Document, ItemId, Order};
use crate::find::NeedleError;
use crate::model::{RevisionNumber, Seq};

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub enum Field {
    #[n(1)]
    Body,
    #[n(2)]
    Command,
    #[n(3)]
    Content,
    #[n(4)]
    Output,
    #[n(5)]
    Report,
}

/// The text on the item is a prefix. The version is the sequence of the event that supplied the text.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partial {
    #[n(1)]
    pub field: Field,
    #[n(2)]
    pub version: Seq,
    #[n(3)]
    pub bytes: u64,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Part {
    #[n(1)]
    pub document: Document,
    #[n(2)]
    pub item: ItemId,
    #[n(3)]
    pub field: Field,
    #[n(4)]
    pub version: Seq,
}

/// Half-open UTF-8 byte offsets. Reads round outwards to whole characters within the byte budget.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    #[n(1)]
    pub start: u64,
    #[n(2)]
    pub end: u64,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartRead {
    #[n(1)]
    Slice {
        #[n(1)]
        part: Part,
        #[n(2)]
        start: u64,
        #[n(3)]
        text: String,
        #[n(4)]
        total_bytes: u64,
    },
    #[n(2)]
    Changed,
    #[n(3)]
    Missing,
    #[n(4)]
    LimitTooSmall,
}

/// The range starts and ends between matches. Searching the passage alone gives the same occurrences.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Passage {
    #[n(1)]
    pub version: Seq,
    #[n(2)]
    pub range: Span,
}

/// In reading order. The item's own matches precede any separate passages of its command output.
/// Each count covers just this entry. Only a proposal answer depends on a title revision.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    #[n(1)]
    pub order: Order,
    #[n(2)]
    pub count: u64,
    #[n(3)]
    pub title: Option<RevisionNumber>,
    #[n(4)]
    pub output: Option<Passage>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub enum Matches {
    #[n(1)]
    Found {
        #[n(1)]
        through: Seq,
        #[n(2)]
        hits: Vec<Hit>,
    },
    #[n(2)]
    Invalid(#[n(1)] NeedleError),
    #[n(3)]
    Missing,
    #[n(5)]
    LimitTooSmall,
}

/// Above this byte length the reader presents a command with separately readable output.
/// Restoring the output must preserve the same presentation and Find destinations.
pub const INLINE_COMMAND: usize = 4096;
