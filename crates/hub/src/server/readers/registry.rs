use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use protocol::client::ErrorCode;
use protocol::client::reader::Document;
use protocol::client::window::{Delta, MAX_ITEMS, MAX_SIDE, ReaderId, Snapshot, Window};
use rrpc::{Context, Error, Feed};
use tokio::sync::watch;

use super::stream::Stream;
use crate::server::lists::failure;
use crate::server::rpc::Service;

// Registries belong to connections. A fresh connection must never accept a delayed move for an old reader.
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub(in crate::server) struct Readers {
    active: Mutex<HashMap<ReaderId, watch::Sender<Request>>>,
}

#[derive(Clone, Copy)]
pub(super) struct Request {
    pub(super) window: Window,
    pub(super) generation: u64,
}

pub(super) struct Registration {
    readers: Arc<Readers>,
    id: ReaderId,
    pub(super) desired: watch::Receiver<Request>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.readers.active.lock().remove(&self.id);
    }
}

// Malformed ends an ordered stream. A well-formed command for an unsupported range
// should leave the reader available for the next move.
fn check(window: Window) -> rrpc::Result<()> {
    if window.valid() {
        return Ok(());
    }
    match window {
        Window::Around { before, after, .. } | Window::At { before, after, .. }
            if before > MAX_SIDE || after > MAX_SIDE =>
        {
            Err(Error::TooLarge)
        }
        Window::Latest { count, .. } if count > MAX_ITEMS => Err(Error::TooLarge),
        Window::Latest { .. } | Window::Around { .. } | Window::At { .. } => Err(Error::Expired),
    }
}

impl Readers {
    pub(in crate::server) fn request(&self, id: ReaderId, window: Window, generation: u64) -> rrpc::Result<()> {
        check(window)?;
        let readers = self.active.lock();
        let sender = readers.get(&id).ok_or(Error::Expired)?;
        sender.send(Request { window, generation }).map_err(|_| Error::Expired)
    }
}

impl Service {
    pub(in crate::server) async fn open_reader(
        &self,
        cx: Context,
        mut document: Document,
        initial: Window,
    ) -> rrpc::Result<Feed<Snapshot, Delta>> {
        self.scan_until(cx.open_deadline(), |_| async {
            check(initial)?;
            let session = self
                .hub
                .live_session(&document.chat)
                .await
                .map_err(|e| if e.code == ErrorCode::NotFound { Error::Expired } else { failure(e.code) })?;
            let changes = session.transcript_changes();
            let resolved = self.resolve_child(&mut document).await?;
            let reader = ReaderId(NEXT.fetch_add(1, Ordering::Relaxed));
            let request = Request { window: initial, generation: 0 };
            let (through, writing) = super::stream::snapshot(&session, &document, initial);
            let baseline = Snapshot { reader, through, writing };
            if !cx.watching() {
                return Ok(Feed::new(baseline, through.get()));
            }
            let (sender, desired) = watch::channel(request);
            self.readers.active.lock().insert(reader, sender);
            let registration = Registration { readers: self.readers.clone(), id: reader, desired };
            let stream = Stream::new(self.clone(), registration, session, changes, document, resolved, &baseline);
            let stream = Arc::new(tokio::sync::Mutex::new(stream));
            Ok(Feed::new(baseline, through.get()).follow(move || {
                let stream = stream.clone();
                async move { stream.lock().await.next().await }
            }))
        })
        .await
    }

    /// A client can name a child by its call before the agent supplies its ID.
    pub(in crate::server) async fn resolve_child(&self, document: &mut Document) -> rrpc::Result<bool> {
        let Some(child) = &mut document.child else { return Ok(true) };
        let id = self.hub.recorded_subagent(document.chat.clone(), child.clone()).await.map_err(|e| failure(e.code))?;
        if let Some(id) = id {
            *child = id;
            return Ok(true);
        }
        Ok(false)
    }
}
