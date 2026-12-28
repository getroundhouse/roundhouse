//! A workspace's setup script. It outlives the connection that started it, so how it ended is read from
//! [`WorkspaceSetup::status`] and never from a lost call.

use super::repo_source::RepoSource;
use super::v7::RPC_TIMEOUT;
use crate::model::SetupAttempt;

#[rrpc::service]
pub trait WorkspaceSetup {
    /// The current run, or the last one until another starts. The value outlives a connection, but not the worker.
    #[subscription]
    fn status() -> State<SetupState, SetupState>;

    /// The reply says only that the worker has the request. Asking again for the attempt it has changes nothing.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn start(attempt: SetupAttempt, request: SetupWorkspace) -> Command<Result<(), SetupRefused>>;

    /// Stops the attempt, including before its script has started. Does nothing for one that has ended, or any other.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn cancel(attempt: SetupAttempt) -> Command<()>;

    /// The end of the log that setup, the archive script and an image build share.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn log() -> Query<String>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupWorkspace {
    /// The project setting on this provider, if overriding the repository's script.
    #[n(1)]
    pub script: Option<String>,
    #[n(2)]
    pub source: RepoSource,
    #[n(3)]
    pub path: String,
    #[n(4)]
    pub env: Vec<(String, String)>,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupRefused {
    /// Another attempt is running.
    #[n(1)]
    Busy,
    /// The worker is archiving its workspace or stopping.
    #[n(2)]
    Closed,
}

impl std::fmt::Display for SetupRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Busy => "setup is already running",
            Self::Closed => "the worker is stopping, so it can't run setup",
        })
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupState {
    /// This worker has run none.
    #[n(1)]
    Idle,
    #[n(2)]
    Running(#[n(1)] SetupAttempt),
    #[n(3)]
    Ended {
        #[n(1)]
        attempt: SetupAttempt,
        #[n(2)]
        outcome: SetupOutcome,
    },
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupOutcome {
    /// 0 too where there's no script to run.
    #[n(1)]
    Exited(#[n(1)] i32),
    /// A signal ended it, whether or not the hub asked.
    #[n(2)]
    Stopped,
    /// The script couldn't be run.
    #[n(3)]
    Failed(#[n(1)] String),
}
