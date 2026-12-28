use std::sync::Arc;

use protocol::client::HubFrame;
use protocol::model::{Seq, SessionId};
use tokio::sync::{broadcast, mpsc};
use tracing::warn;

use crate::hub::Hub;
use crate::scheduling::SessionHandle;
use crate::server::Outgoing;
use crate::session::LiveItem;

/// The log is always the source of durable events: live items only say that it has moved, so a slow client can fall
/// behind and catch up without losing anything.
pub(in super::super) async fn pump(
    hub: Arc<Hub>,
    chat: SessionHandle,
    id: SessionId,
    subscription_id: u64,
    mut next: Seq,
    frames: mpsc::Sender<Outgoing>,
) {
    let mut live = chat.transcript().subscribe();
    'resync: loop {
        let snapshot = chat.transcript().snapshot();
        if send_through(&hub, &id, subscription_id, &mut next, snapshot.last_seq, &frames).await.is_err() {
            return;
        }
        let tail = snapshot.tail;
        if frames.send(HubFrame::Tail { subscription_id, tail }.into()).await.is_err() {
            return;
        }
        loop {
            let received = tokio::select! {
                received = live.recv() => received,
                () = chat.ended() => return,
            };
            let item = match received {
                Ok(item) => item,
                // Missed live items. The log has every durable event, and a new snapshot replaces
                // the tail, so this loses nothing.
                Err(broadcast::error::RecvError::Lagged(_)) => continue 'resync,
                Err(broadcast::error::RecvError::Closed) => return,
            };
            if item.version <= snapshot.version {
                continue;
            }
            let sent = match item.item {
                LiveItem::Appended { seq } => send_through(&hub, &id, subscription_id, &mut next, seq, &frames).await,
                LiveItem::Rewritten => continue 'resync,
                LiveItem::Delta(delta) => {
                    frames.send(HubFrame::Delta { subscription_id, delta }.into()).await.map_err(|_| ())
                }
            };
            if sent.is_err() {
                return;
            }
        }
    }
}

async fn send_through(
    hub: &Arc<Hub>,
    id: &SessionId,
    subscription_id: u64,
    next: &mut Seq,
    through: Seq,
    frames: &mpsc::Sender<Outgoing>,
) -> Result<(), ()> {
    while *next <= through {
        // Reading ahead could send an event before the last delta of the message it finishes.
        let page = hub.read_page(id.clone(), *next, through).await;
        let page = page.map_err(|e| {
            warn!(
                name: "client.log_unread",
                session_id = %id,
                error = %e,
                "Couldn't read the log for a subscriber"
            );
        })?;
        if page.is_empty() {
            return Ok(());
        }
        for event in page {
            *next = event.seq.next();
            frames.send(HubFrame::Event { subscription_id, event }.into()).await.map_err(|_| ())?;
        }
    }
    Ok(())
}
