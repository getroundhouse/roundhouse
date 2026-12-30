use crate::provider::machines::GithubCredentials;
use crate::versions::Versions;

pub const WORKER_PROTOCOL_VERSION: u32 = 8;
/// Only an explicitly approved transition can stop the previous version during an update.
pub const RETIRES: Option<u32> = Some(7);
pub const HUB_SPEAKS: Versions = Versions::only(WORKER_PROTOCOL_VERSION);

/// The worker refuses new work, ends what it runs, and closes this link once the hub has recorded what its executions
/// did. Neither this nor the close says how a prompt or chat ended, and a lost link looks the same. Only its
/// provider can confirm exit.
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum StopOutcome {
    #[n(1)]
    Stopping,
}

#[rrpc::service]
pub trait Worker {
    #[rpc(timeout = crate::worker::v8::RPC_TIMEOUT)]
    fn build() -> Query<String>;

    /// Bind once per worker process. A new connection must confirm the same source.
    #[rpc(timeout = crate::worker::v8::RPC_TIMEOUT)]
    fn bind_github(source: GithubCredentials) -> Command<()>;

    #[rpc(timeout = crate::worker::v8::RPC_TIMEOUT)]
    fn shutdown() -> Command<StopOutcome>;
}
