use std::io;
use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::frame;
use protocol::frame::Call;
use protocol::model::HubId;
use protocol::provider::{
    ANSWERED_WITHIN, BaseImageMade, Create, Destroy, EndWorker, Hello, HelloReply, Instances, KillWorker,
    MakeBaseImage, PROVIDER_PROTOCOL_VERSION, ProviderFrame, ProviderOutcome, ProviderRequest, ProviderResponse, Start,
    WorkerState, WorkerStateReply,
};
use protocol::versions::Versions;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tracing::warn;

use crate::{Provider, ProviderError};

/// Called once the hub's hello has said which hub it is, since a provider works only with that hub's instances.
pub type MakeProvider = Box<dyn FnOnce(&Hello) -> Result<Arc<dyn Provider>, ProviderError> + Send>;

/// Replies still being worked out when the hub closes `reader` are dropped, since the next hub asks again.
pub async fn serve<R, W>(make: MakeProvider, build: &str, reader: R, writer: W) -> io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (frames, outgoing) = mpsc::channel::<ProviderFrame>(64);
    let writing = tokio::spawn(write_frames(writer, outgoing));
    let mut make = Some(make);
    let mut serving: Option<(HubId, Arc<dyn Provider>)> = None;
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        frame::clear_buffer(&mut line);
        let limit = u64::try_from(frame::MAX_FRAME_BYTES).unwrap_or(u64::MAX).saturating_add(1);
        if (&mut reader).take(limit).read_until(b'\n', &mut line).await? == 0 {
            break;
        }
        if line.len() > frame::MAX_FRAME_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the hub sent an oversized frame"));
        }
        let Call { id, request } = match frame::read_call::<ProviderRequest>(&line) {
            Ok(call) => call,
            Err(e) => {
                warn!(
                    name: "provider.request_unread",
                    kind = ?e.classify(),
                    column = e.column(),
                    "Ignoring a request that didn't parse"
                );
                continue;
            }
        };
        let reply = move |outcome| ProviderFrame::Reply { id, outcome };
        match (request, &serving) {
            (Ok(ProviderRequest::Hello(hub)), _) => {
                let outcome = hello_outcome(&mut make, &mut serving, &hub, build).await;
                let _ = frames.send(reply(outcome)).await;
            }
            (_, None) => {
                let refused = ApiError::new(ErrorCode::VersionMismatch, "the first request must be hello");
                let _ = frames.send(reply(ProviderOutcome::Error(refused))).await;
            }
            // A newer hub's, so it's refused as one this provider doesn't do, rather than leaving the hub waiting.
            (Err(e), Some(_)) => {
                let refused = ApiError::unsupported_request("this provider", build, Some(&e));
                let _ = frames.send(reply(ProviderOutcome::Error(refused))).await;
            }
            (Ok(request), Some((_, provider))) => answer_on_a_task(provider.clone(), request, id, frames.clone()),
        }
    }
    writing.abort();
    Ok(())
}

/// Half a minute short of how long the hub waits, so the hub hears why, rather than only that the provider took too
/// long.
const GIVES_UP_AFTER: Duration = Duration::from_secs(ANSWERED_WITHIN.as_secs() - 30);

/// Answers `request` on a spawned task, so a slow request, such as starting a VM, doesn't hold up the rest, and one
/// whose answer panics or never comes is still answered. Giving up drops the provider's future, as the [`Provider`]
/// trait says.
fn answer_on_a_task(
    provider: Arc<dyn Provider>,
    request: ProviderRequest,
    id: u64,
    frames: mpsc::Sender<ProviderFrame>,
) {
    tokio::spawn(async move {
        let answering =
            tokio::spawn(async move { tokio::time::timeout(GIVES_UP_AFTER, answer(provider.as_ref(), request)).await });
        let outcome = match answering.await {
            Ok(Ok(Ok(response))) => ProviderOutcome::Response(response),
            Ok(Ok(Err(e))) => ProviderOutcome::Error(e.to_api_error()),
            Ok(Err(_)) => ProviderOutcome::Error(ApiError::new(
                ErrorCode::Worker,
                format!("the provider didn't finish within {GIVES_UP_AFTER:?}, so the request was given up on"),
            )),
            Err(e) => ProviderOutcome::Error(ApiError::new(ErrorCode::Internal, format!("answering: {e}"))),
        };
        let _ = frames.send(ProviderFrame::Reply { id, outcome }).await;
    });
}

async fn write_frames<W: AsyncWrite + Unpin>(mut writer: W, mut frames: mpsc::Receiver<ProviderFrame>) {
    while let Some(frame) = frames.recv().await {
        let line = match frame::encode(&frame) {
            Ok(line) => line,
            Err(e) => {
                warn!(name: "provider.reply_unencoded", error = %e, "A reply didn't encode");
                continue;
            }
        };
        if writer.write_all(&line).await.is_err() || writer.flush().await.is_err() {
            return;
        }
    }
}

async fn hello_outcome(
    make: &mut Option<MakeProvider>,
    serving: &mut Option<(HubId, Arc<dyn Provider>)>,
    hub: &Hello,
    build: &str,
) -> ProviderOutcome {
    let (provider, chosen) = match hello(make, serving, hub) {
        Ok(ready) => ready,
        Err(e) => return ProviderOutcome::Error(e),
    };
    let environment = match provider.environment().await {
        Ok(environment) => environment,
        Err(e) => return ProviderOutcome::Error(e.to_api_error()),
    };
    ProviderOutcome::Response(ProviderResponse::Hello(HelloReply {
        protocol_version: chosen,
        info: provider.info().await.map(Box::new),
        provider: provider.name().to_string(),
        build: build.to_string(),
        capabilities: provider.capabilities(),
        environment,
    }))
}

/// A later hello, as from a hub that lost its replies, gets the same answer.
fn hello(
    make: &mut Option<MakeProvider>,
    serving: &mut Option<(HubId, Arc<dyn Provider>)>,
    hub: &Hello,
) -> Result<(Arc<dyn Provider>, u32), ApiError> {
    let theirs = Versions::from_hello(hub.protocol_version, Some(hub.oldest_protocol_version));
    let ours = Versions::only(PROVIDER_PROTOCOL_VERSION);
    let Some(chosen) = ours.newest_shared(theirs) else {
        let message = format!("this provider speaks {ours} of the provider protocol, and the hub {theirs}");
        return Err(ApiError::new(ErrorCode::VersionMismatch, message));
    };
    if let Some((serving_id, provider)) = serving {
        if *serving_id != hub.hub_id {
            return Err(ApiError::new(ErrorCode::Conflict, format!("this provider is serving hub {serving_id}")));
        }
        return Ok((provider.clone(), chosen));
    }
    let make = make.take().ok_or_else(|| ApiError::new(ErrorCode::Internal, "the provider couldn't be made"))?;
    let provider = make(hub).map_err(|e| e.to_api_error())?;
    *serving = Some((hub.hub_id.clone(), provider.clone()));
    Ok((provider, chosen))
}

async fn answer(provider: &dyn Provider, request: ProviderRequest) -> Result<ProviderResponse, ProviderError> {
    use protocol::provider::Incoming as R;
    match request.dispatch::<ProviderResponse>() {
        R::Create(Create { instance_id, from, size }, reply) => {
            provider.create(&instance_id, from.as_ref(), size).await.map(reply)
        }
        R::Start(Start { instance_id, workers, ticket }, reply) => {
            provider.start(&instance_id, &workers, Some(&ticket)).await.map(reply)
        }
        R::EndWorker(EndWorker { instance_id }, reply) => provider.end_worker(&instance_id).await.map(reply),
        R::KillWorker(KillWorker { instance_id }, reply) => provider.kill_worker(&instance_id).await.map(reply),
        R::Destroy(Destroy { instance_id }, reply) => provider.destroy(&instance_id).await.map(reply),
        R::MakeBaseImage(MakeBaseImage { instance_id, report_storage }, reply) => {
            let allocated = provider.make_base_image(&instance_id).await?;
            Ok(reply(BaseImageMade { allocated_bytes: allocated.filter(|_| report_storage) }))
        }
        R::List(reply) => Ok(reply(Instances { instances: provider.list().await? })),
        R::WorkerState(WorkerState { instance_id }, reply) => {
            let state = provider.worker_state(&instance_id).await?;
            Ok(reply(WorkerStateReply { state }))
        }
        R::OpenPreflight(launch, reply) => Ok(reply(provider.open_preflight(&launch).await?)),
        // Answered before any request reaches here.
        R::Hello(_, _) => Err(ProviderError::Unsupported("say hello twice")),
        R::Unknown => Err(ProviderError::Unsupported("answer a request from a newer hub")),
    }
}
