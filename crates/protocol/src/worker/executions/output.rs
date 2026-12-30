use crate::capability::output::{CoverLine, CoverWait};
use crate::model::RunId;
use crate::tail::{Covering, Retrying, StreamDelta, TailMessage};

/// What a run is writing, and nothing the log says, such as which subagents carry on in the background.
#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveOutput {
    /// `None` with no agent running.
    #[n(1)]
    pub run: Option<RunId>,
    #[n(2)]
    pub messages: Vec<TailMessage>,
    #[n(3)]
    pub retrying: Option<Retrying>,
    #[n(4)]
    pub covering: Option<Covering>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveUpdate {
    #[n(1)]
    pub run: RunId,
    #[n(2)]
    pub change: LiveChange,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveChange {
    #[n(1)]
    Wrote(#[n(1)] StreamDelta),
    #[n(2)]
    Retrying(#[n(1)] Retrying),
    #[n(3)]
    Covering(#[n(1)] CoverLine),
    #[n(4)]
    Covered(#[n(1)] CoverWait),
}

#[rrpc::message]
#[derive(Clone, PartialEq, Eq)]
pub enum FilePart {
    /// Empty only at the end of the file.
    #[n(1)]
    Bytes(
        #[n(1)]
        #[cbor(with = "rrpc::minicbor::bytes")]
        Vec<u8>,
    ),
    /// The worker has let go of the file, or never had it.
    #[n(2)]
    Gone,
}

impl FilePart {
    /// The most that one holds.
    pub const MAX: usize = 1 << 20;
}
