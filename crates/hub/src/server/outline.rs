use std::sync::Arc;

use protocol::client::ErrorCode;
use protocol::client::transcripts::{OutlineChange, OutlineCursor, OutlineOutcome};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::{Seq, SessionId};
use rrpc::{Change, Context, Error, Feed, Result};
use tokio::sync::{Mutex, watch};

use super::lists::failure;
use super::rpc::Service;
use crate::session::LiveSession;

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
            let session = self
                .scan_until(cx.open_deadline(), |_| async {
                    match self.hub.live_session(&id).await {
                        Ok(session) => Ok(Some(session)),
                        Err(e) if e.code == ErrorCode::NotFound => Ok(None),
                        Err(e) => Err(failure(e.code)),
                    }
                })
                .await?;
            let Some(session) = session else { return Ok(Feed::new(OutlineOutcome::TranscriptMissing, 0)) };
            let changes = session.transcript_changes();
            Some(Arc::new(Mutex::new(Following { session, changes, through: Seq::default() })))
        } else {
            None
        };

        let opening = watching.clone();
        let feed = self.finite(
            cx,
            move |store, scan, bytes| {
                let outcome = store.outline(id, cursor, scan, bytes)?;
                // The first change follows delivery of this page, even when the client needs more pages.
                if let (Some(opening), OutlineOutcome::Found(page)) = (opening, &outcome) {
                    opening.blocking_lock().through = page.through;
                }
                Ok(outcome)
            },
            |outcome| match outcome {
                OutlineOutcome::Found(outline) => outline.through.get(),
                OutlineOutcome::TranscriptMissing | OutlineOutcome::CursorExpired => 0,
            },
        )?;
        let Some(watching) = watching else { return Ok(feed) };
        let service = self.clone();
        Ok(feed.follow(move || {
            let watching = watching.clone();
            let service = service.clone();
            async move { watching.lock().await.next(&service).await }
        }))
    }
}

struct Following {
    session: Arc<LiveSession>,
    changes: watch::Receiver<()>,
    through: Seq,
}

impl Following {
    async fn next(&mut self, service: &Service) -> Result<Change<Vec<OutlineChange>>> {
        let mut revoked = service.access.revoked().clone();
        let session = self.session.clone();
        tokio::select! {
            biased;
            ended = revoked.wait_for(|v| *v) => Err(if ended.is_ok() { Error::Unauthorized } else { Error::Unavailable }),
            () = session.until_ended() => Err(Error::Expired),
            change = self.advance(service) => change,
        }
    }

    async fn advance(&mut self, service: &Service) -> Result<Change<Vec<OutlineChange>>> {
        let last = loop {
            let saved = self.session.last_seq();
            if saved > self.through {
                break saved;
            }
            self.changes.changed().await.map_err(|_| Error::Expired)?;
        };
        let id = self.session.id.clone();
        let after = self.through;
        let until = tokio::time::Instant::now().into_std() + INITIAL_READ;
        let read = service
            .scan_until(until, |scan| async move {
                service
                    .hub
                    .blocking(move |store| store.outline_changes(&id, after, last, &scan))
                    .await
                    .map_err(|e| failure(e.code))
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
