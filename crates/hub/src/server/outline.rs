use protocol::client::transcripts::{OutlineChange, OutlineCursor, OutlineOutcome};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::{ChatId, Seq};
use rrpc::{Change, Context, Error, Feed, Result};
use tokio::sync::watch;

use super::rpc::Service;

impl Service {
    pub(super) async fn open_outline(
        &self,
        cx: Context,
        id: ChatId,
        cursor: Option<OutlineCursor>,
    ) -> Result<Feed<OutlineOutcome, Vec<OutlineChange>>> {
        let watching = if cx.watching() {
            if cursor.is_some() {
                return Err(Error::Malformed);
            }
            let transcript = self
                .scan_until(cx.open_deadline(), |_| async {
                    match self.hub.transcript(&id).await.map_err(|e| super::chats::gone(&e.into())) {
                        Ok(transcript) => Ok(Some(transcript)),
                        Err(Error::Expired) => Ok(None),
                        Err(e) => Err(e),
                    }
                })
                .await?;
            let Some(transcript) = transcript else { return Ok(Feed::new(OutlineOutcome::TranscriptMissing, 0)) };
            let changes = transcript.changes();
            Some((transcript, changes))
        } else {
            None
        };

        let chat = id.clone();
        let scan = self.finite_scan(
            cx,
            move |store, scan, bytes| store.outline(chat, cursor, scan, bytes),
            |outcome| match outcome {
                OutlineOutcome::Found(outline) => outline.through.get(),
                OutlineOutcome::TranscriptMissing | OutlineOutcome::CursorExpired => 0,
            },
        )?;
        let Some((transcript, changes)) = watching else { return Ok(Feed::deferred(scan)) };
        let service = self.clone();
        Ok(Feed::deferred_with(async move {
            let (outcome, position) = scan.await?;
            // The first change follows this page, even when the client needs more pages.
            let through = Seq::new(position);
            Ok((outcome, position, Following { service, id, transcript, changes, through }))
        }))
    }
}

struct Following {
    service: Service,
    id: ChatId,
    transcript: std::sync::Arc<crate::chat::Transcript>,
    changes: watch::Receiver<()>,
    through: Seq,
}

impl rrpc::FeedSource<Vec<OutlineChange>> for Following {
    async fn next(&mut self) -> Result<Change<Vec<OutlineChange>>> {
        let mut revoked = self.service.access.revoked().clone();
        tokio::select! {
            biased;
            ended = revoked.wait_for(|v| *v) => Err(if ended.is_ok() { Error::Unauthorized } else { Error::Unavailable }),
            change = self.advance() => change,
        }
    }
}

impl Following {
    async fn advance(&mut self) -> Result<Change<Vec<OutlineChange>>> {
        let last = loop {
            let saved = self.transcript.last_seq();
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
