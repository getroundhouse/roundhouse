use std::sync::Arc;

use parking_lot::Mutex;
use protocol::frame::{self, Call};
use protocol::worker::{ToWorker, WorkerFrame, WorkerRequest, WorkerResponse};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, watch};

use crate::dispatch::{default_dispatch, handle_request};
use crate::handle::{WorkerAnswer, WorkerState};
use crate::sender::WorkerSender;

/// Serves the JSON-lines worker protocol over `(reader, writer)` using `state` until the stream closes, a `Stop`
/// request arrives, or `stop` signals shutdown.
pub async fn serve_stream<R, W>(
    reader: R,
    writer: W,
    state: Arc<Mutex<WorkerState>>,
    sender_slot: Arc<Mutex<Option<WorkerSender>>>,
    mut stop: watch::Receiver<bool>,
) where
    R: AsyncRead + Send + Unpin + 'static,
    W: AsyncWrite + Send + Unpin + 'static,
{
    let (tx, rx) = mpsc::unbounded_channel::<WorkerFrame>();
    let sender = WorkerSender::new(tx);
    *sender_slot.lock() = Some(sender.clone());

    let writer_task = tokio::spawn(write_frames(writer, rx));

    let mut lines = BufReader::new(reader).lines();
    loop {
        let next = tokio::select! {
            biased;
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    break;
                }
                continue;
            }
            line = lines.next_line() => line,
        };
        let Ok(Some(line)) = next else { break };
        let request = match ToWorker::decode(line.as_bytes()) {
            Ok(ToWorker::Answer(answer)) => {
                let scripted = state.lock().scripted.clone();
                if let Some(scripted) = scripted {
                    scripted.deliver_answer(answer);
                }
                continue;
            }
            Ok(ToWorker::Call(Call { id, request: Ok(request) })) => (id, request),
            Ok(ToWorker::Call(Call { id, request: Err(err) })) => {
                let _ = sender.reply(
                    id,
                    Err(protocol::client::ApiError::new(protocol::client::ErrorCode::InvalidRequest, err.to_string())),
                );
                continue;
            }
            Err(_) => continue,
        };
        let (id, request) = request;
        if matches!(request, WorkerRequest::Stop) {
            let _ = sender.reply(id, Ok(WorkerResponse::Ok));
            break;
        }
        let answer =
            handle_request(&state, &request).unwrap_or_else(|| default_dispatch(&state, &sender, request.clone()));
        deliver_answer(id, request, answer, &state, &sender);
    }

    stop_agents(&state);
    *sender_slot.lock() = None;
    drop(sender);
    let _ = writer_task.await;
}

/// Writes each frame until the channel closes or the stream fails, then shuts the stream.
async fn write_frames<W: AsyncWrite + Unpin>(mut writer: W, mut rx: mpsc::UnboundedReceiver<WorkerFrame>) {
    while let Some(frame) = rx.recv().await {
        let Ok(bytes) = frame::encode(&frame) else { continue };
        if writer.write_all(&bytes).await.is_err() {
            break;
        }
        if writer.flush().await.is_err() {
            break;
        }
    }
    let _ = writer.shutdown().await;
}

/// As a worker that goes ends the agents it runs.
fn stop_agents(state: &Mutex<WorkerState>) {
    let (scripted, sessions) = {
        let state = state.lock();
        (state.scripted.clone(), state.agents.keys().cloned().collect::<Vec<_>>())
    };
    let Some(scripted) = scripted else { return };
    for session in sessions {
        scripted.stop(&session);
    }
}

fn deliver_answer(
    id: u64,
    request: WorkerRequest,
    answer: WorkerAnswer,
    state: &Arc<Mutex<WorkerState>>,
    sender: &WorkerSender,
) {
    match answer {
        WorkerAnswer::Now(outcome) => {
            let _ = sender.reply(id, outcome);
        }
        WorkerAnswer::Later(later) => {
            let sender = sender.clone();
            tokio::spawn(async move {
                if let Ok(outcome) = later.await {
                    let _ = sender.reply(id, outcome);
                }
            });
        }
        WorkerAnswer::Hold(release) => {
            let (state, sender) = (Arc::clone(state), sender.clone());
            tokio::spawn(async move {
                let _ = release.await;
                let answer = default_dispatch(&state, &sender, request.clone());
                deliver_answer(id, request, answer, &state, &sender);
            });
        }
    }
}
