use std::future::ready;
use std::sync::Arc;

use parking_lot::Mutex;
use print_shop::{Catalog, Labels, Rename, Title};
use rrpc::{AtRevision, Change, Context, Error, Feed, HandlerResult, Result};
use tokio::sync::{broadcast, oneshot};

pub(super) fn title(name: &str) -> Title {
    Title { name: name.to_owned() }
}

#[derive(Clone, Default)]
pub(super) struct Shop(Arc<Mutex<Records>>);

#[derive(Default)]
struct Records {
    name: Option<Title>,
    revision: u64,
    changes: Option<broadcast::Sender<AtRevision<Title>>>,
    label: Option<Title>,
    pause: Option<oneshot::Sender<()>>,
}

impl Catalog for Shop {
    async fn rename(&self, cx: Context, request: Title) -> HandlerResult<Rename> {
        let (committed, pause) = {
            let mut records = self.0.lock();
            if request.name.trim().is_empty() {
                return cx.reply(Rename::Empty);
            }
            records.name = Some(request.clone());
            records.revision += 1;
            let committed = AtRevision { value: request, revision: records.revision };
            if let Some(tx) = &records.changes {
                let _ = tx.send(committed.clone());
            }
            (committed, records.pause.take())
        };
        // The lost-reply test disconnects here, after the write and before the reply.
        if let Some(pause) = pause {
            pause.send(()).unwrap();
            return std::future::pending().await;
        }
        cx.reply(Rename::Accepted(committed))
    }

    fn current(&self, cx: Context) -> impl Future<Output = HandlerResult<Option<Title>>> {
        ready(cx.reply(self.0.lock().name.clone()))
    }

    fn title(&self, cx: Context) -> impl Future<Output = Result<Feed<Option<Title>, Title>>> {
        // A rename cannot slip between the baseline and registration under this lock.
        let mut records = self.0.lock();
        let feed = Feed::new(records.name.clone(), records.revision);
        if !cx.watching() {
            return ready(Ok(feed));
        }
        let changes = records.changes.get_or_insert_with(|| broadcast::channel(4).0).subscribe();
        let receiver = Arc::new(tokio::sync::Mutex::new(changes));
        ready(Ok(feed.follow(move || {
            let receiver = receiver.clone();
            async move {
                let change = receiver.lock().await.recv().await.map_err(|error| match error {
                    broadcast::error::RecvError::Lagged(_) => Error::Lagged,
                    broadcast::error::RecvError::Closed => Error::Disconnected,
                })?;
                Ok(Change::Value { value: change.value, through: change.revision })
            }
        })))
    }
}

impl Labels for Shop {
    fn rename(&self, cx: Context, request: Title) -> impl Future<Output = HandlerResult<()>> {
        self.0.lock().label = Some(request);
        ready(cx.reply(()))
    }

    fn current(&self, cx: Context) -> impl Future<Output = HandlerResult<Option<Title>>> {
        ready(cx.reply(self.0.lock().label.clone()))
    }
}

impl Shop {
    pub(super) fn interrupt_after_commit(&self) -> oneshot::Receiver<()> {
        let (tx, rx) = oneshot::channel();
        self.0.lock().pause = Some(tx);
        rx
    }
}
