use protocol::Build;
use protocol::client::{ApiError, ErrorCode};
use protocol::versions::Versions;
use protocol::worker::{HelloReply, WORKER_PROTOCOL_VERSION, WorkerResponse};

/// A worker speaks only its own version, and takes a hub whose hello names it, since once a protocol breaks, a hub
/// also speaks the version before its current one, as `docs/principles/versions.md` says.
pub(super) fn hello(
    build: Build,
    newest: u32,
    oldest: Option<u32>,
    streams: bool,
    durable_retries_v1: bool,
) -> Result<WorkerResponse, ApiError> {
    let (ours, hub) = (Versions::only(WORKER_PROTOCOL_VERSION), Versions::from_hello(newest, oldest));
    let Some(chosen) = ours.newest_shared(hub) else {
        let message = format!("the hub speaks {hub}, and this worker speaks {ours}");
        return Err(ApiError::new(ErrorCode::VersionMismatch, message));
    };
    Ok(WorkerResponse::Hello(HelloReply {
        streams,
        durable_retries_v1,
        protocol_version: chosen,
        build: Some(build.version().to_string()),
        reports_what_it_holds: true,
        takes_history: agents::descriptions()
            .into_iter()
            .filter(|agent| agent.capabilities.conversation.handoff.is_some())
            .map(|agent| agent.kind)
            .collect(),
    }))
}
