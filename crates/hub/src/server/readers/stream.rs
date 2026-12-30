use protocol::capability::approvals::Asks;
use protocol::client::reader::{Body, Document, Order, Writing};
use protocol::client::window::{CallGroup, Change, Delta, Snapshot, Waiting, Window};
use protocol::client_to_hub::INITIAL_READ;
use protocol::event::NoticeLevel;
use protocol::model::{Place, Seq};
use protocol::tail::Tail;
use rrpc::Error;
use tokio::sync::watch;

use super::query::failed;
use super::registry::{Registration, Request};
use crate::chat::Transcript;
use crate::server::rpc::Service;
use crate::store::{Loaded, ReaderError, View};

type Delivery = rrpc::Change<Delta>;

#[derive(PartialEq)]
enum History {
    Pending,
    Due,
    Complete,
}

enum Wake {
    Move,
    Chat,
    Schedule,
    Fill,
}

#[derive(Default, PartialEq)]
struct Extent {
    last: Place,
    earlier: bool,
    later: bool,
}

pub(super) struct Stream {
    service: Service,
    registration: Registration,
    transcript: std::sync::Arc<Transcript>,
    changes: watch::Receiver<()>,
    schedule: watch::Receiver<()>,
    document: Document,
    resolved: bool,
    through: Seq,
    sent: Option<Vec<Order>>,
    /// A group can grow past the window with nothing in it changing.
    groups: Vec<CallGroup>,
    waiting: Option<Waiting>,
    extent: Extent,
    history: History,
    had_writing: bool,
}

pub(super) fn snapshot(transcript: &Transcript, document: &Document, window: Window) -> (Seq, Option<Writing>) {
    let (seq, tail) = transcript.writing(document.child.as_ref(), window.follows());
    (seq, (tail != Tail::default()).then(|| Writing::new(tail)))
}

impl Stream {
    pub(super) fn new(
        service: Service,
        registration: Registration,
        transcript: std::sync::Arc<Transcript>,
        changes: watch::Receiver<()>,
        document: Document,
        resolved: bool,
        baseline: &Snapshot,
    ) -> Self {
        Self {
            schedule: service.hub.watch(View::Controls(document.chat.clone())),
            service,
            registration,
            transcript,
            changes,
            document,
            resolved,
            through: baseline.through,
            had_writing: baseline.writing.is_some(),
            sent: None,
            groups: Vec::new(),
            waiting: None,
            extent: Extent::default(),
            history: History::Pending,
        }
    }
}

impl rrpc::FeedSource<Delta> for Stream {
    async fn next(&mut self) -> rrpc::Result<Delivery> {
        let mut revoked = self.service.access.revoked().clone();
        let delivery = tokio::select! {
            biased;
            ended = revoked.wait_for(|v| *v) => return Err(if ended.is_ok() { Error::Unauthorized } else { Error::Unavailable }),
            delivery = self.advance() => delivery?,
        };
        self.service.access.registered()?;
        Ok(delivery)
    }
}

impl Stream {
    async fn advance(&mut self) -> rrpc::Result<Delivery> {
        loop {
            let (wake, request) = self.wake().await?;
            let saved = self.transcript.last_seq();
            // Even at the same sequence a turn starting can have cleared Retry.
            let retry = self.waiting.as_ref().is_some_and(|waiting| waiting.retry.is_some());
            match wake {
                // The app discards whatever is still on its way for the old window.
                Wake::Move => {
                    self.sent = None;
                    self.waiting = None;
                }
                Wake::Chat if self.history != History::Due && saved == self.through && !retry => {
                    // A writer gets one turn ahead of history. Then even continuous typing
                    // shares the next delivery with a batch of saved items.
                    let (seq, writing) = snapshot(&self.transcript, &self.document, request.window);
                    if seq == self.through {
                        if writing.is_some() || self.had_writing {
                            self.had_writing = writing.is_some();
                            if self.history == History::Pending {
                                self.history = History::Due;
                            }
                            return Ok(self.delta(request, Change::Writing(writing), None));
                        }
                        if self.history == History::Complete {
                            continue;
                        }
                    }
                }
                Wake::Chat | Wake::Schedule | Wake::Fill => {}
            }
            self.schedule.mark_unchanged();
            let deadline = tokio::time::Instant::now().into_std() + INITIAL_READ;
            let service = self.service.clone();
            let loaded = service.scan_until(deadline, |_| self.load(request.window)).await;
            if self.registration.desired.has_changed().map_err(|_| Error::Expired)? {
                continue;
            }
            let Some(batch) = loaded? else {
                self.history = History::Complete;
                self.through = self.through.max(saved);
                self.had_writing = false;
                self.sent = None;
                return Ok(self.delta(request, Change::Missing, None));
            };
            let previous = self.through;
            let delivery = self.deliver(request, batch);
            if matches!(delivery, Delivery::Progress(_)) && self.through == previous {
                continue;
            }
            return Ok(delivery);
        }
    }

    async fn wake(&mut self) -> rrpc::Result<(Wake, Request)> {
        let desired = &mut self.registration.desired;
        // Logging a prompt wakes the transcript. After that even a disconnect can change its handoff.
        let sending = self.waiting.as_ref().is_some_and(|waiting| !waiting.sent.is_empty());
        let wake = tokio::select! {
            biased;
            moved = desired.changed() => moved.map(|()| Wake::Move),
            changed = self.schedule.changed(), if sending => changed.map(|()| Wake::Schedule),
            changed = self.changes.changed() => changed.map(|()| Wake::Chat),
            () = std::future::ready(()), if self.history != History::Complete => Ok(Wake::Fill),
        }
        .map_err(|_| Error::Expired)?;
        // A move that raced the wake still takes precedence over writing and history.
        let request = desired.borrow_and_update();
        Ok((if request.has_changed() { Wake::Move } else { wake }, *request))
    }

    async fn load(&mut self, window: Window) -> rrpc::Result<Option<Loaded>> {
        let mut batch = self.read_batch(window).await?;
        if !self.resolved {
            // Check after the read. A launch included in this batch may have given the
            // child its ID before the live chat announced that save.
            let named = self.document.child.clone();
            self.resolved = self.service.resolve_child(&mut self.document).await?;
            if named != self.document.child {
                self.sent = None;
                batch = self.read_batch(window).await?;
            }
        }
        Ok(batch)
    }

    async fn read_batch(&self, window: Window) -> rrpc::Result<Option<Loaded>> {
        let (document, through, sent) = (self.document.clone(), self.through, self.sent.clone());
        let memory = self.service.hub.delivery_memory(&document.chat);
        let batch = self
            .service
            .hub
            .read_store(move |store| Ok(store.read_window(&document, window, through, sent.as_deref(), &memory)))
            .await?;
        match batch {
            Err(ReaderError::Missing) => Ok(None),
            result => result.map(Some).map_err(|e| failed(&e)),
        }
    }

    fn deliver(&mut self, request: Request, mut batch: Loaded) -> Delivery {
        // Goes at client protocol 9. Older apps on 7 draw nothing for a server request.
        // Waiting already carries the live form. Send a readable notice in its place in the window.
        for item in &mut batch.items {
            if let Body::ApprovalRequested { request, .. } = &item.body
                && matches!(request.asks, Asks::Server(_))
                && batch.waiting.requests.iter().any(|open| open.order.id == item.order.id)
            {
                item.body = Body::Notice {
                    level: NoticeLevel::Info,
                    message: "An MCP server needs an answer. Open this chat in an updated app to respond, or stop the turn to dismiss the request.".into(),
                };
            }
        }
        let Loaded { through, visible, items, reset, complete, last, earlier, later, groups, .. } = batch;
        let news = self.newly_waiting(batch.waiting);
        let extent = Extent { last, earlier, later };
        self.history = if complete { History::Complete } else { History::Pending };
        self.through = through;
        let same = self.sent.as_ref() == Some(&visible) && items.is_empty() && self.groups == groups;
        self.groups.clone_from(&groups);
        let old_extent = std::mem::replace(&mut self.extent, extent);
        let previous = self.sent.replace(visible.clone());
        // SQLite may already have a commit the chat hasn't announced, or another save
        // may have followed the read. Never attach writing from a different boundary.
        let (seq, writing) = snapshot(&self.transcript, &self.document, request.window);
        let writing = if seq == through { writing } else { None };
        let unchanged = !self.had_writing && writing.is_none();
        self.had_writing = writing.is_some();
        let change = if reset || previous.is_none() {
            Change::Replace { newest: items, writing, complete, groups }
        } else if unchanged && same {
            if old_extent == self.extent && news.is_none() {
                return Delivery::Progress(through.get());
            }
            Change::Covered
        } else {
            Change::Patch { order: visible, changed: items, writing, complete, groups }
        };
        self.delta(request, change, news)
    }

    /// `None` when the app already has it.
    fn newly_waiting(&mut self, now: Waiting) -> Option<Waiting> {
        if self.waiting.as_ref() == Some(&now) {
            return None;
        }
        self.waiting = Some(now.clone());
        Some(now)
    }

    fn delta(&self, request: Request, change: Change, waiting: Option<Waiting>) -> Delivery {
        let Extent { last, earlier, later } = self.extent;
        let Request { window, generation } = request;
        let value = Delta { window, generation, through: self.through, change, last, earlier, later, waiting };
        Delivery::Value { through: self.through.get(), value }
    }
}
