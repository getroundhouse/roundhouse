use protocol::model::RunId;

/// Who an event is from, which decides what it may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// Something the hub knows itself.
    Hub,
    /// `current` is false for a leftover from one that's been replaced, which mustn't change the session's status.
    /// `numbered` is kept with it, so a hub that connects to the worker again drops what the worker sends it again.
    Run { run: RunId, current: bool, numbered: Option<u64>, timing: Option<protocol::event::EventTiming> },
}

impl Origin {
    pub(super) fn run(self) -> Option<RunId> {
        match self {
            Origin::Hub => None,
            Origin::Run { run, .. } => Some(run),
        }
    }

    pub(super) fn speaks_for_session(self) -> bool {
        match self {
            Origin::Hub => true,
            Origin::Run { current, .. } => current,
        }
    }
}
