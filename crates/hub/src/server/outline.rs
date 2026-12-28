use protocol::client::transcripts::{OutlineChange, OutlineCursor, OutlineOutcome};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::{Seq, SessionId};
use rrpc::{Change, Context, Error, Feed, Result};
use tokio::sync::watch;

use super::rpc::Service;
use crate::scheduling::SessionHandle;

impl Service {
    pub(super) async fn open_outline(
        &self,
        cx: Context,
        id: SessionId,
        cursor: Option<OutlineCursor>,
    ) -> Result<Feed<OutlineOutcome, Vec<OutlineChange>>> {
        let watching = if cx.watching() {
            if cursor.is_some() {
                return Err(Error::Malformed);
            }
            let chat = self
                .scan_until(cx.open_deadline(), |_| async {
                    match self.chat(&id).await {
                        Ok(chat) => Ok(Some(chat)),
                        Err(Error::Expired) => Ok(None),
                        Err(e) => Err(e),
                    }
                })
                .await?;
            let Some(chat) = chat else { return Ok(Feed::new(OutlineOutcome::TranscriptMissing, 0)) };
            let changes = chat.transcript().changes();
            Some((chat, changes))
        } else {
            None
        };

        let session = id.clone();
        let scan = self.finite_scan(
            cx,
            move |store, scan, bytes| store.outline(session, cursor, scan, bytes),
            |outcome| match outcome {
                OutlineOutcome::Found(outline) => outline.through.get(),
                OutlineOutcome::TranscriptMissing | OutlineOutcome::CursorExpired => 0,
            },
        )?;
        let Some((chat, changes)) = watching else { return Ok(Feed::deferred(scan)) };
        let service = self.clone();
        Ok(Feed::deferred_with(async move {
            let (outcome, position) = scan.await?;
            // The first change follows this page, even when the client needs more pages.
            let through = Seq::new(position);
            Ok((outcome, position, Following { service, id, chat, changes, through }))
        }))
    }
}

struct Following {
    service: Service,
    id: SessionId,
    chat: SessionHandle,
    changes: watch::Receiver<()>,
    through: Seq,
}

impl rrpc::FeedSource<Vec<OutlineChange>> for Following {
    async fn next(&mut self) -> Result<Change<Vec<OutlineChange>>> {
        let mut revoked = self.service.access.revoked().clone();
        let chat = self.chat.clone();
        tokio::select! {
            biased;
            ended = revoked.wait_for(|v| *v) => Err(if ended.is_ok() { Error::Unauthorized } else { Error::Unavailable }),
            () = chat.ended() => Err(Error::Expired),
            change = self.advance() => change,
        }
    }
}

impl Following {
    async fn advance(&mut self) -> Result<Change<Vec<OutlineChange>>> {
        let last = loop {
            let saved = self.chat.transcript().last_seq();
            if saved > self.through {
                break saved;
            }
            self.changes.changed().await.map_err(|_| Error::Expired)?;
        };
        let id = self.id.clone();
        let after = self.through;
        let until = tokio::time::Instant::now().into_std() + INITIAL_READ;
        let service = &self.service;
        let read = service
            .scan_until(until, |scan| {
                service.hub.read_store(move |store| store.outline_changes(&id, after, last, &scan))
            })
            .await;
        let (value, through) = match read {
            Err(Error::Timeout) => return Err(Error::Lagged),
            other => other?,
        };
        self.through = through;
        Ok(if value.is_empty() {
            Change::Progress(through.get())
        } else {
            Change::Value { value, through: through.get() }
        })
    }
}
