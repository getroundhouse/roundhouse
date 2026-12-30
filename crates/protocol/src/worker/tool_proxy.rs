use std::num::NonZeroU16;

use super::{ReadToolFiles, TOOL_FILE_TRANSFER, ToolFiles};
use crate::client::ApiError;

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
    #[rpc(timeout = crate::worker::v8::RPC_TIMEOUT)]
    fn listen(preferred: Option<NonZeroU16>) -> Command<ListenOutcome>;

    /// The files a call to Roundhouse's own tools names, while the hub is still answering that call.
    #[subscription(read_timeout = TOOL_FILE_TRANSFER)]
    fn files(request: ReadToolFiles) -> Snapshot<Result<ToolFiles, ApiError>>;
}
