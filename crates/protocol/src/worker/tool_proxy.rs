use std::num::NonZeroU16;

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum ListenOutcome {
    #[n(1)]
    Listening(#[n(1)] NonZeroU16),
    #[n(2)]
    Unavailable,
    #[n(3)]
    Stopping,
}

#[rrpc::service]
pub trait ToolProxy {
    /// Prefer the remembered port on first bind. Later calls return the live listener.
    #[rpc(timeout = crate::worker::v7::RPC_TIMEOUT, retry = safe)]
    fn listen(preferred: Option<NonZeroU16>) -> Command<ListenOutcome>;
}
