//! Full-duplex in-memory [`WorkerLink`] wired through the production [`super::reading::read_frames`] and
//! [`super::acks::acknowledge`] pipeline over `tokio::io::duplex`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};

use protocol::client::ApiError;
use protocol::frame;
use protocol::model::{InstanceId, WorkspaceId};
use protocol::worker::{AskAnswer, ToWorker, WorkerFrame, WorkerRequest, WorkerResponse};
use providers::Provider;
use tokio::io::{AsyncWriteExt as _, DuplexStream, ReadHalf, WriteHalf};
use tokio::sync::{Mutex as AsyncMutex, mpsc, watch};
use tracing::Instrument as _;

use super::acks::{self, Acks};
use super::carrier::Carrier;
use super::{WorkerLink, WorkerLinkId, reading};
use crate::calls::Calls;
use crate::frames::FrameReader;
use crate::hub::Hub;
use crate::spans;

const BUFFER_BYTES: usize = 64 * 1024;

/// A call or ask answer written by the hub onto the in-memory worker stream.
#[derive(Debug)]
pub enum IncomingFromHub {
    Call { id: u64, request: Box<WorkerRequest> },
    AskAnswer(Box<AskAnswer>),
}

/// Cloneable sender that pushes [`WorkerFrame`]s (both replies and unsolicited frames) into the hub's real
/// `read_frames` pipeline in FIFO order.
#[derive(Clone)]
pub struct WorkerSender {
    frames: mpsc::UnboundedSender<WorkerFrame>,
}

impl WorkerSender {
    pub fn send(&self, frame: WorkerFrame) -> bool {
        self.frames.send(frame).is_ok()
    }

    pub fn reply(&self, id: u64, outcome: Result<WorkerResponse, ApiError>) -> bool {
        self.send(WorkerFrame::Reply { id, outcome: outcome.into() })
    }
}

/// The worker side of an in-memory [`WorkerLink`]. Dropping it closes the worker's stream and signals [`Carrier::end`].
pub struct WorkerEnd {
    incoming: FrameReader<ReadHalf<DuplexStream>>,
    sender: WorkerSender,
    stop: watch::Receiver<bool>,
    _ended: EndedGuard,
}

impl WorkerEnd {
    pub fn sender(&self) -> WorkerSender {
        self.sender.clone()
    }

    pub fn reply(&self, id: u64, outcome: Result<WorkerResponse, ApiError>) -> bool {
        self.sender.reply(id, outcome)
    }

    pub fn send(&self, frame: WorkerFrame) -> bool {
        self.sender.send(frame)
    }

    /// Reads the next decoded call or ask answer from the hub, returning `None` once the hub closes its end or kills
    /// the carrier.
    pub async fn next_from_hub(&mut self) -> Option<IncomingFromHub> {
        loop {
            let line = tokio::select! {
                read = self.incoming.next() => match read {
                    Ok(Some(line)) => line,
                    Ok(None) | Err(_) => return None,
                },
                changed = self.stop.wait_for(|stopped| *stopped) => {
                    let _ = changed;
                    return None;
                }
            };
            match ToWorker::decode(line) {
                Ok(ToWorker::Call(call)) => {
                    if let Ok(request) = call.request {
                        return Some(IncomingFromHub::Call { id: call.id, request: Box::new(request) });
                    }
                }
                Ok(ToWorker::Answer(answer)) => return Some(IncomingFromHub::AskAnswer(Box::new(answer))),
                Err(_) => {}
            }
        }
    }

    /// Convenience helper that skips ask answers and yields the next `(call_id, WorkerRequest)`.
    pub async fn next_call(&mut self) -> Option<(u64, WorkerRequest)> {
        loop {
            match self.next_from_hub().await? {
                IncomingFromHub::Call { id, request } => return Some((id, *request)),
                IncomingFromHub::AskAnswer(_) => {}
            }
        }
    }
}

struct EndedGuard(watch::Sender<bool>);

impl Drop for EndedGuard {
    fn drop(&mut self) {
        self.0.send_replace(true);
    }
}

impl WorkerLink {
    /// Opens an in-memory full-duplex worker link wired into the hub's real `read_frames` and `acknowledge` tasks.
    pub(crate) fn in_memory(
        hub: &Arc<Hub>,
        provider: Arc<dyn Provider>,
        workspace_id: WorkspaceId,
        instance_id: InstanceId,
        version: u32,
        build: Option<String>,
    ) -> (Arc<Self>, WorkerEnd) {
        let (hub_io, worker_io) = tokio::io::duplex(BUFFER_BYTES);
        let (hub_read, hub_write) = tokio::io::split(hub_io);
        let (worker_read, worker_write) = tokio::io::split(worker_io);
        let (stop_tx, stop_rx) = watch::channel(false);
        let (ended_tx, ended_rx) = watch::channel(false);
        let link = Arc::new(Self {
            id: WorkerLinkId::next(),
            calls: Calls::new(Box::new(hub_write)),
            closed: watch::channel(false).0,
            kept: AtomicBool::new(false),
            carrier: Carrier::InMemory { stop: stop_tx, ended: ended_rx },
            held: AsyncMutex::new(None),
            acks: Acks::default(),
            left: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            dropped: AtomicBool::new(false),
            build: OnceLock::from(build),
            version: OnceLock::from(version),
            reports: OnceLock::from(true),
            tool_servers: watch::Sender::default(),
        });
        let span = spans::worker(&workspace_id, &instance_id);
        tokio::spawn(acks::acknowledge(Arc::clone(hub), Arc::clone(&link)).instrument(span.clone()));
        tokio::spawn(
            reading::read_frames(
                Arc::clone(hub),
                provider,
                Arc::clone(&link),
                workspace_id,
                instance_id,
                Box::new(hub_read),
            )
            .instrument(span),
        );
        let (frames_tx, frames_rx) = mpsc::unbounded_channel();
        tokio::spawn(write_worker_frames(worker_write, frames_rx, stop_rx.clone()));
        let end = WorkerEnd {
            incoming: FrameReader::new(worker_read),
            sender: WorkerSender { frames: frames_tx },
            stop: stop_rx,
            _ended: EndedGuard(ended_tx),
        };
        (link, end)
    }
}

async fn write_worker_frames(
    mut write: WriteHalf<DuplexStream>,
    mut queued: mpsc::UnboundedReceiver<WorkerFrame>,
    mut stop: watch::Receiver<bool>,
) {
    loop {
        let frame = tokio::select! {
            biased;
            Ok(_) = stop.wait_for(|stopped| *stopped) => break,
            next = queued.recv() => match next {
                Some(frame) => frame,
                None => break,
            },
        };
        let Ok(line) = frame::encode(&frame) else { continue };
        if write.write_all(&line).await.is_err() || write.flush().await.is_err() {
            break;
        }
    }
    let _ = write.shutdown().await;
}
