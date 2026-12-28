use std::sync::Weak;

use hub_scheduling::{InMemory, Stream};
use protocol::attachment::{Attachment, AttachmentBytes, NewAttachment};
use protocol::model::SessionId;
use protocol::worker::sessions::{FilePart, SessionsClient, WorkerEvent};
use rrpc::{Error, ProcessedWatch, ProcessingError};
use tokio::sync::{mpsc, oneshot};
use tracing::warn;

use crate::hub::Hub;
use crate::worker_link::WorkerLinkId;

/// Why a chat can't go on with the connection it had. Whoever dialed the worker replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Lost {
    /// It can also be that the hub couldn't record an event.
    #[error("the worker's events ended")]
    Events(#[source] ProcessingError),
    /// Whether the worker has the command is unknown, or the connection can take no more for this chat.
    #[error("a command to the worker failed")]
    Command(#[source] Error),
    #[error("the hub couldn't read or save the chat")]
    Storage,
}

/// The connection commands go on now.
pub(super) struct Link {
    pub(super) id: WorkerLinkId,
    pub(super) client: SessionsClient,
    /// `None` while it opens.
    pub(super) watch: Option<ProcessedWatch>,
}

pub(super) struct Record {
    pub(super) event: rrpc::Event<WorkerEvent, u64>,
    pub(super) saved: oneshot::Sender<rrpc::Result<()>>,
}

/// Each watch has a separate address. Dropping the receiver refuses records from a replaced watch.
pub(super) async fn open(
    session: SessionId,
    saved: Result<Option<rrpc::Cursor>, Lost>,
    client: SessionsClient,
    records: mpsc::Sender<Record>,
    hub: Weak<Hub>,
) -> Result<ProcessedWatch, Lost> {
    let saved = saved?;
    let from = |cursor: Option<rrpc::Cursor>| {
        let events = client.events(session.clone());
        let events = if let Some(cursor) = cursor { events.after(cursor) } else { events };
        let (records, files) =
            (records.clone(), Files { client: client.clone(), session: session.clone(), hub: hub.clone() });
        events.process_with(move |event| {
            let (records, files) = (records.clone(), files.clone());
            async move {
                files.keep(&event.value).await?;
                let (saved, done) = oneshot::channel();
                records.send(Record { event, saved }).await.map_err(|_| Error::Unavailable)?;
                done.await.map_err(|_| Error::Unavailable)?
            }
        })
    };
    let opened = match from(saved).watch().await {
        Err(ProcessingError::Exchange(Error::GenerationLost)) if saved.is_some() => from(None).watch().await,
        opened => opened,
    };
    opened.map_err(Lost::Events)
}

/// Where the hub gets the files that events name.
#[derive(Clone)]
struct Files {
    client: SessionsClient,
    session: SessionId,
    hub: Weak<Hub>,
}

impl Files {
    /// Before the event is recorded, so a client never asks for a file the hub doesn't have yet. One that can't be had
    /// is left out, since the worker would send the event again for as long as the hub refused it.
    async fn keep(&self, event: &WorkerEvent) -> rrpc::Result<()> {
        let WorkerEvent::Said { said, .. } = event else { return Ok(()) };
        for file in &said.files {
            let data = match self.read(file).await {
                Ok(Some(data)) => data,
                Ok(None) => {
                    self.missing(file, "the worker no longer has it");
                    continue;
                }
                // The next connection sends the event again.
                Err(Error::Disconnected) => return Err(Error::Disconnected),
                Err(error) => {
                    self.missing(file, error);
                    continue;
                }
            };
            let Some(hub) = self.hub.upgrade() else { return Err(Error::Unavailable) };
            let kept = NewAttachment { attachment: file.clone(), data: AttachmentBytes::new(data) };
            hub.keep_from_agent(&self.session, vec![kept]).await;
        }
        Ok(())
    }

    /// `None` if the worker has let go of it.
    async fn read(&self, file: &Attachment) -> rrpc::Result<Option<Vec<u8>>> {
        let mut read = Vec::new();
        while (read.len() as u64) < file.size_bytes {
            match self.client.file(self.session.clone(), file.id.clone(), read.len() as u64).await? {
                FilePart::Bytes(part) if !part.is_empty() => read.extend(part),
                FilePart::Bytes(_) | FilePart::Gone => return Ok(None),
            }
        }
        Ok(Some(read))
    }

    fn missing(&self, file: &Attachment, why: impl std::fmt::Display) {
        let (session_id, attachment) = (&self.session, &file.id);
        warn!(name: "attachment.unread", %session_id, %attachment, error = %why, "Couldn't read a file from the agent");
    }
}

/// Catching up proves nothing until the worker has said what it still has from before. It says what it runs first, and
/// until then what's recorded can be of the worker before.
pub(super) fn stream_of(link: Option<&Link>, memory: &InMemory) -> Stream {
    let Some(link) = link else { return Stream::Disconnected };
    let Some(watch) = &link.watch else { return Stream::CatchingUp };
    if !watch.ready() {
        return Stream::Disconnected;
    }
    let reconciled = memory.reconciled_with(watch.cursor().source);
    if watch.caught_up() && reconciled { Stream::CaughtUp } else { Stream::CatchingUp }
}
