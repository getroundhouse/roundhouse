use std::future::Future;
use std::sync::Arc;

use protocol::client::listed::Listed;
use protocol::client::{ApiError, HubFrame, HubNotice};
use protocol::model::Level;
use tokio::sync::{broadcast, mpsc};
use tracing::warn;

use crate::hub::Notices;
use crate::server::{Closer, Outgoing};

/// Sends a subscription's list, before anything else it's sent. False once the connection has gone.
pub(super) async fn send_listed(frames: &mpsc::Sender<Outgoing>, subscription_id: u64, listed: Listed) -> bool {
    frames.send(HubFrame::Listed { subscription_id, listed }.into()).await.is_ok()
}

/// Whenever it falls behind the feed, it's sent where it stands again in place of the notices it missed. Where that
/// can't be read, `closer` closes the connection, so the client follows everything again rather than going on without
/// what it missed.
pub(super) async fn forward<F: Future<Output = Result<Listed, ApiError>>>(
    mut feed: Notices,
    level: &Level,
    subscription_id: u64,
    frames: &mpsc::Sender<Outgoing>,
    closer: &Closer,
    mut list: impl FnMut() -> F,
) {
    loop {
        let frame = match feed.recv().await {
            Ok(notice) if matches!(level, Level::Proposal { .. }) => {
                let (Level::Proposal { id }, HubNotice::Proposal(proposal)) = (level, &*notice) else { continue };
                if *id != proposal.id {
                    continue;
                }
                HubFrame::Listed { subscription_id, listed: Listed::Proposal(proposal.into()) }
            }
            Ok(notice) if notice.level().as_ref() == Some(level) => {
                HubFrame::Notice { subscription_id, notice: Arc::unwrap_or_clone(notice) }
            }
            Ok(_) => continue,
            Err(broadcast::error::RecvError::Lagged(_)) => match list().await {
                Ok(listed) => HubFrame::Listed { subscription_id, listed },
                Err(error) => {
                    let message = error.message;
                    warn!(
                        name: "client.fell_behind",
                        ?level,
                        error = message,
                        "Closing the connection of a subscriber that fell behind and can't be listed again"
                    );
                    closer.close();
                    return;
                }
            },
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if frames.send(frame.into()).await.is_err() {
            return;
        }
    }
}
