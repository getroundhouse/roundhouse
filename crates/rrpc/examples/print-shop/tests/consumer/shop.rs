use std::collections::HashMap;
use std::sync::Arc;

use print_shop::{Catalog, Labels, Rename, Title};
use rrpc::{Change, Context, Error, Feed, HandlerResult, Operation, Receipt, Reply, Result, Transaction};
use tokio::sync::{Mutex, broadcast};

pub(super) fn title(name: &str) -> Title {
    Title { name: name.to_owned() }
}

#[derive(Clone, Default)]
pub(super) struct Shop(Arc<Mutex<Records>>);

#[derive(Default)]
struct Records {
    revoked: bool,
    pause: Option<tokio::sync::oneshot::Sender<()>>,
    name: Option<Title>,
    revision: u64,
    saved: HashMap<(&'static str, Vec<u8>), Vec<u8>>,
    changes: Option<broadcast::Sender<(Title, u64)>>,
}

impl Transaction for Records {
    fn fingerprint(&self, input: &[u8]) -> [u8; 32] {
        ring::digest::digest(&ring::digest::SHA256, input).as_ref().try_into().unwrap()
    }

    fn lookup(&mut self, op: &Operation) -> Result<Option<Receipt>> {
        self.saved.get(&(op.method(), op.id().key().to_vec())).map(|bytes| rrpc::decode(bytes)).transpose()
    }

    fn insert(&mut self, op: &Operation, receipt: Receipt) -> Result<()> {
        self.saved.insert((op.method(), op.id().key().to_vec()), rrpc::encode(receipt)?);
        Ok(())
    }
}

impl Shop {
    pub(super) async fn interrupt_after_commit(&self) -> tokio::sync::oneshot::Receiver<()> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.0.lock().await.pause = Some(tx);
        rx
    }

    pub(super) async fn revoke(&self) {
        self.0.lock().await.revoked = true;
    }
}

impl Catalog for Shop {
    async fn rename(&self, cx: Context, request: Title) -> HandlerResult<Rename> {
        let mut records = self.0.lock().await;
        if records.revoked {
            return Err(Error::Unauthorized);
        }
        let mut changed = false;
        let reply = cx.operation()?.resolve(&mut *records, |tx| {
            changed = true;
            Ok(Reply::committed(Rename::Accepted(request.clone()), tx.revision + 1))
        })?;
        if changed {
            records.name = Some(request.clone());
            records.revision += 1;
            if let Some(tx) = &records.changes {
                let _ = tx.send((request, records.revision));
            }
        }
        if let Some(committed) = records.pause.take() {
            drop(records);
            committed.send(()).unwrap();
            return std::future::pending().await;
        }
        Ok(reply.into())
    }

    async fn current(&self, cx: Context) -> HandlerResult<Title> {
        cx.reply(self.0.lock().await.name.clone().ok_or(Error::Unavailable)?)
    }

    async fn titles(&self, cx: Context) -> Result<Feed<Vec<Title>, Title>> {
        let mut records = self.0.lock().await;
        let feed = Feed::new(records.name.clone().into_iter().collect(), records.revision);
        if !cx.watching() {
            return Ok(feed);
        }
        let changes = records.changes.get_or_insert_with(|| broadcast::channel(4).0).subscribe();
        let receiver = Arc::new(Mutex::new(changes));
        Ok(feed.follow(move || {
            let receiver = receiver.clone();
            async move {
                let (value, through) = receiver.lock().await.recv().await.map_err(|_| Error::Lagged)?;
                Ok(Change::Value { value, through })
            }
        }))
    }
}

impl Labels for Shop {
    async fn rename(&self, cx: Context, request: Title) -> HandlerResult<Rename> {
        let mut records = self.0.lock().await;
        cx.operation()?.resolve(&mut *records, |_| Ok(Reply::new(Rename::Accepted(request)))).map(Into::into)
    }
}
