use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::frame::{self, Call};
use protocol::worker::{
    GitCredentialSet, Hello, ToWorker, ToolServersSet, WorkerFrame, WorkerOutcome, WorkerRequest, WorkerResponse,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::{debug, error, warn};

use super::pictures::Pictures;
use super::scripts::setup_requested;
use super::{Outgoing, Worker, handle, hello};

/// Enough for a burst of what agents say, without holding much for a hub that's slow to read.
const QUEUED_FRAMES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    /// It asked the worker to stop, or never asked it to keep running without a hub.
    Stop,
    /// It asked the worker to keep running without a hub, and never to stop, or it went before saying hello.
    Lost,
}

pub(crate) struct Closing {
    pub(crate) ended: Ended,
    frames: mpsc::Sender<Outgoing>,
    writer: JoinHandle<()>,
}

impl Closing {
    /// Waits until everything sent has been written. The outbox has to have let go of it first.
    pub(crate) async fn finish(self) {
        drop(self.frames);
        let _ = self.writer.await;
    }

    /// Stops writing, without sending what hasn't gone yet. The outbox keeps that for the next hub, if this one asked.
    pub(crate) fn abandon(self) {
        self.writer.abort();
    }
}

/// A worker `refused` answers every call by saying so, and sends nothing else.
pub(crate) async fn serve<R, W>(
    worker: &Worker,
    reader: R,
    writer: W,
    refused: Option<String>,
    mut dialed: Option<connection_iroh::Connection>,
) -> Closing
where
    R: AsyncRead + Send + Unpin + 'static,
    W: AsyncWrite + Send + Unpin + 'static,
{
    let (frames, outgoing) = mpsc::channel(QUEUED_FRAMES);
    let pictures = Pictures::default();
    let feeds = pictures.feeds.clone();
    let writer = tokio::spawn(write_frames(writer, outgoing, pictures));
    // `None` until the hub has said hello, and then whether it asked the worker to keep running without it.
    let mut keep_running = None;
    let mut calls = tokio::task::JoinSet::new();
    let mut asked_to_stop = false;
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    while let Some(line) = next_line(&mut reader, &mut line).await {
        let Call { id, request } = match line {
            ToWorker::Call(call) => call,
            // A refused hub was asked nothing.
            ToWorker::Answer(answer) => {
                if refused.is_none() {
                    worker.state.asks.answer(answer);
                }
                continue;
            }
        };
        let reply = move |answer: Result<WorkerResponse, ApiError>| {
            let outcome = answer.map_or_else(WorkerOutcome::Error, WorkerOutcome::Response);
            Outgoing::from(Arc::new(WorkerFrame::Reply { id, outcome }))
        };
        if let Some(reason) = &refused {
            let _ = frames.send(reply(Err(ApiError::new(ErrorCode::Conflict, reason.clone())))).await;
            continue;
        }
        // Answered here rather than on spawned tasks, since what the hub asks in them has to hold for every call after,
        // and when the connection ends, or happen in the order it was asked, as typing does.
        match request {
            Ok(WorkerRequest::Hello(asked)) => {
                // Goes at worker protocol 7 if it requires streams on iroh. A hub on 6 can omit the offer.
                let streams = asked.streams && dialed.is_some();
                let metrics = asked.metrics_v1;
                if let Some(keep) = greet(worker, &frames, asked, streams, reply).await {
                    keep_running = Some(keep);
                    if streams && let Some(connection) = dialed.take() {
                        serve_streams(worker, connection, metrics, &feeds, &mut calls, &frames);
                    }
                }
            }
            Ok(WorkerRequest::Stop) => {
                asked_to_stop = true;
                let _ = frames.send(reply(Ok(WorkerResponse::Ok))).await;
            }
            Ok(WorkerRequest::GitCredentialSet(GitCredentialSet { credential })) => {
                let answer = worker.state.git_environment.set(credential).await;
                let _ = frames.send(reply(answer.map(|()| WorkerResponse::Ok))).await;
            }
            Ok(WorkerRequest::ToolServersSet(ToolServersSet { servers })) => {
                worker.state.tools.proxy.set(servers);
                let _ = frames.send(reply(Ok(WorkerResponse::Ok))).await;
            }
            request => {
                queue(worker, &frames, reply, request).await;
            }
        }
    }
    let ended = if asked_to_stop || keep_running == Some(false) { Ended::Stop } else { Ended::Lost };
    Closing { ended, frames, writer }
}

async fn queue(
    worker: &Worker,
    frames: &mpsc::Sender<Outgoing>,
    reply: impl FnOnce(Result<WorkerResponse, ApiError>) -> Outgoing + Copy + Send + 'static,
    request: Result<WorkerRequest, serde_json::Error>,
) {
    let Some(request) = hand_to_terminal(worker, frames, reply, request).await else { return };
    // Each call runs on a spawned task, so a stop read after this could otherwise be handled before the
    // setup it's for has begun.
    if matches!(request, Ok(WorkerRequest::SetupWorkspace(_))) {
        setup_requested(&worker.state);
    }
    let (worker, frames) = (worker.clone(), frames.clone());
    tokio::spawn(async move {
        let answer = handle(&worker.state, &worker.forwarders, request).await;
        let _ = frames.send(reply(answer)).await;
    });
}

fn serve_streams(
    worker: &Worker,
    connection: connection_iroh::Connection,
    metrics: bool,
    feeds: &std::sync::OnceLock<connection_rpc::feeds::Feeds>,
    calls: &mut tokio::task::JoinSet<()>,
    frames: &mpsc::Sender<Outgoing>,
) {
    if metrics && let Some(queue) = &worker.state.config.metrics {
        queue.start(|| super::usage::observe(&worker.state));
        calls.spawn(queue.clone().deliver(connection.clone()));
    }
    // Lets tests observe the synchronous spawn decision rather than wait on silence when a hub omits `metrics_v1`.
    #[cfg(any(test, feature = "testing"))]
    tracing::info!(
        name: "worker.metrics_delivery",
        spawned = !calls.is_empty(),
        "Decided whether to spawn metrics delivery for this hub"
    );
    let _ = feeds.set(connection_rpc::feeds::Feeds::new(connection.clone()));
    calls.spawn(independent(worker.clone(), connection, frames.clone()));
}

async fn independent(worker: Worker, connection: connection_iroh::Connection, frames: mpsc::Sender<Outgoing>) {
    connection_rpc::serve(connection, WorkerRequest::route, move |request, _| {
        let worker = worker.clone();
        // Closing::finish waits for the last sender. Even a call that replies on its own stream may have
        // cleanup to finish on stop, such as removing a cancelled clone's temporary checkout.
        let pending = frames.clone();
        async move {
            let answer = handle(&worker.state, &worker.forwarders, request).await;
            drop(pending);
            answer
        }
    })
    .await;
}

/// Hands typing and fits to their terminal as they're read, so they reach it in order. Gives back any other request.
async fn hand_to_terminal(
    worker: &Worker,
    frames: &mpsc::Sender<Outgoing>,
    reply: impl FnOnce(Result<WorkerResponse, ApiError>) -> Outgoing + Send + 'static,
    request: Result<WorkerRequest, serde_json::Error>,
) -> Option<Result<WorkerRequest, serde_json::Error>> {
    let terminals = &worker.state.terminals;
    let handed = match request {
        Ok(WorkerRequest::TerminalTyped(typed)) => terminals.typed(typed),
        Ok(WorkerRequest::TerminalFit(fit)) => {
            let (fitted, frames) = (terminals.fit(fit), frames.clone());
            tokio::spawn(async move {
                let answer = match fitted {
                    Ok(fitted) => fitted.await.map(WorkerResponse::TerminalFit),
                    Err(refused) => Err(refused),
                };
                let _ = frames.send(reply(answer)).await;
            });
            return None;
        }
        request => return Some(request),
    };
    let _ = frames.send(reply(handed.map(|()| WorkerResponse::Ok))).await;
    None
}

/// `None` unless the worker speaks the hub's version, and otherwise whether it asked to keep running without it.
async fn greet(
    worker: &Worker,
    frames: &mpsc::Sender<Outgoing>,
    asked: Hello,
    streams: bool,
    reply: impl FnOnce(Result<WorkerResponse, ApiError>) -> Outgoing,
) -> Option<bool> {
    let Hello { protocol_version, oldest_protocol_version, keep_running_without_hub, .. } = asked;
    let answer =
        hello(worker.state.config.build, protocol_version, oldest_protocol_version, streams, asked.durable_retries_v1);
    let greeted = answer.is_ok();
    let _ = frames.send(reply(answer)).await;
    if !greeted {
        return None;
    }
    // After the reply, so the hub knows which version this is before anything else reaches it.
    worker.state.outbox.attach(frames.clone(), keep_running_without_hub).await;
    let connection = worker.state.outbox.connection().await;
    worker.state.asks.ask_again(connection, asked.durable_retries_v1).await;
    Some(keep_running_without_hub)
}

/// `None` once the hub has stopped sending, or sent more than a frame can hold.
async fn next_line<R: AsyncRead + Unpin>(reader: &mut BufReader<R>, line: &mut Vec<u8>) -> Option<ToWorker> {
    loop {
        frame::clear_buffer(line);
        let limit = u64::try_from(frame::MAX_FRAME_BYTES).unwrap_or(u64::MAX).saturating_add(1);
        match (&mut *reader).take(limit).read_until(b'\n', line).await {
            Ok(0) => return None,
            Ok(_) => {}
            Err(e) => {
                warn!(name: "hub.unread", error = %e, "Couldn't read from the hub");
                return None;
            }
        }
        if line.len() > frame::MAX_FRAME_BYTES {
            error!(name: "hub.frame_too_large", "A frame from the hub is too large");
            return None;
        }
        match ToWorker::decode(line) {
            Ok(read) => return Some(read),
            Err(e) => {
                warn!(
                    name: "hub.frame_unread",
                    kind = ?e.classify(),
                    column = e.column(),
                    "Ignoring a frame that didn't parse"
                );
            }
        }
    }
}

/// Lets go of each frame's permit only once it's written. Shutting `writer` waits until the hub has everything, as on
/// a stream a worker dialed.
async fn write_frames<W: AsyncWrite + Unpin>(
    mut writer: W,
    mut frames: mpsc::Receiver<Outgoing>,
    mut pictures: Pictures,
) {
    while let Some(next) = frames.recv().await {
        let Some(Outgoing { frame: item, written }) = pictures.route(next) else { continue };
        let line = match frame::encode(item.as_ref()) {
            Ok(line) => line,
            Err(e) => {
                error!(name: "hub.frame_unencoded", error = %e, "Couldn't encode a frame");
                continue;
            }
        };
        if let Err(e) = writer.write_all(&line).await.and(writer.flush().await) {
            // The hub is gone. Keep draining, so agents stop cleanly rather than blocking on us.
            debug!(name: "hub.unwritten", error = %e, "Couldn't write to the hub");
        }
        drop(written);
    }
    if let Err(e) = writer.shutdown().await {
        debug!(name: "hub.unshut", error = %e, "Couldn't finish what goes to the hub");
    }
}
