//! Empties a worker's workspace so its files can be archived.

use super::ArchiveScript;
use super::v7::RPC_TIMEOUT;

#[rrpc::service]
pub trait Archiving {
    /// `None` until the hub asks. The value outlives a connection, but not the worker.
    #[subscription]
    fn progress() -> State<Option<ArchiveProgress>, Option<ArchiveProgress>>;

    /// Asks for a step and any before it that isn't done. The reply says only that the worker has the request, and
    /// asking again is harmless. One worker takes one attempt, and any other is a conflict, since what's closed stays
    /// closed until the worker exits.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn prepare(attempt: u64, step: ArchiveStep) -> Command<()>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub enum ArchiveStep {
    /// Take no more work. Stop still ends what's running.
    #[n(1)]
    Close,
    /// Cancel the setup script and wait for everything that uses the workspace's files. Asked again after
    /// [`ArchiveReached::DrainFailed`], it tries setup and terminals again. If the failure was an agent that wasn't
    /// seen to exit, only a replacement worker can succeed.
    #[n(2)]
    Drain,
    #[n(3)]
    Script(#[n(1)] Box<ArchiveScript>),
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveProgress {
    #[n(1)]
    pub attempt: u64,
    #[n(2)]
    pub reached: ArchiveReached,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveReached {
    /// The worker admits nothing new. It says nothing about what was already admitted.
    #[n(1)]
    Closed,
    /// Every earlier delivery has its outcome on its session's stream, and no process of the workspace is left.
    #[n(2)]
    Drained,
    /// Something wasn't seen to exit, so it may still be using the files.
    #[n(3)]
    DrainFailed(#[n(1)] String),
    #[n(4)]
    ScriptRunning,
    #[n(5)]
    ScriptEnded {
        /// `None` for one that a signal ended or that never started.
        #[n(1)]
        code: Option<i32>,
        #[n(2)]
        error: Option<String>,
    },
    /// An earlier worker started the script and nobody saw how it ended. It never runs again for this attempt.
    #[n(6)]
    ScriptUnknown,
}
