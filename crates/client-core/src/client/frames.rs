use std::io::{BufRead, BufReader};
use std::sync::Arc;

use protocol::client::{HubFrame, ReplyOutcome};
use protocol::frame;

use super::connection::{ClientError, Inner, SubscriptionItem};
use super::subscribing::fell_behind;

pub(super) fn read_frames(inner: &Arc<Inner>, stream: impl std::io::Read) {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        frame::clear_buffer(&mut line);
        match reader.read_until(b'\n', &mut line) {
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                if let Some(link) = inner.projects.get() {
                    link.ended(true);
                }
                break;
            }
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let parsed = match frame::decode::<HubFrame>(&line) {
            Ok(parsed) => parsed,
            Err(e) => {
                fail_unreadable_reply(inner, &line, &e);
                continue;
            }
        };
        if let HubFrame::Reply { id, outcome } = parsed {
            if let Some(reply) = inner.pending.lock().remove(&id) {
                let _ = reply.send(match outcome {
                    ReplyOutcome::Response(response) => Ok(response),
                    ReplyOutcome::Error(error) => Err(ClientError::Api(error)),
                });
            }
        } else {
            feed(inner, parsed);
        }
    }
    end_connection(inner);
}

pub(super) fn feed(inner: &Inner, frame: HubFrame) -> bool {
    match frame {
        HubFrame::Reply { .. } => return false,
        HubFrame::Event { subscription_id, event } => {
            deliver(inner, subscription_id, SubscriptionItem::Event(Box::new(event)));
        }
        HubFrame::Tail { subscription_id, tail } => deliver(inner, subscription_id, SubscriptionItem::Tail(tail)),
        HubFrame::Delta { subscription_id, delta } => {
            deliver(inner, subscription_id, SubscriptionItem::Delta(delta));
        }
        HubFrame::Notice { subscription_id, notice } => {
            deliver(inner, subscription_id, SubscriptionItem::Notice(Box::new(notice)));
        }
        HubFrame::Terminal { subscription_id, update } => {
            deliver(inner, subscription_id, SubscriptionItem::Terminal(update));
        }
        HubFrame::TerminalPicture { subscription_id, picture } => {
            deliver(inner, subscription_id, SubscriptionItem::TerminalPicture(Box::new(picture)));
        }
        HubFrame::Listed { subscription_id, listed } => {
            deliver(inner, subscription_id, SubscriptionItem::Listed(Box::new(listed)));
        }
    }
    true
}

pub(super) fn end_connection(inner: &Inner) {
    *inner.disconnected.lock() = true;
    inner.folding.disconnected();
    if let Some(link) = inner.projects.get() {
        link.ended(false);
    }
    if let Some(app) = &inner.application {
        if let Some(owner) = app.owner.upgrade() {
            owner.close();
        }
        let _ = app.signal.try_send(());
    }
    let pending: Vec<_> = inner.pending.lock().drain().collect();
    for (_, reply) in pending {
        let _ = reply.send(Err(ClientError::Disconnected));
    }
    // Dropping the senders closes each channel once what's in it has been read, and `ended` says why.
    inner.subscriptions.lock().clear();
}

/// A hub can be a different version, so a reply might not decode, and without this whoever made the
/// call would wait forever. Anything else this can't read gets skipped.
fn fail_unreadable_reply(inner: &Inner, line: &[u8], error: &serde_json::Error) {
    let Some(id) = frame::reply_id(line) else { return };
    if let Some(reply) = inner.pending.lock().remove(&id) {
        let _ = reply.send(Err(ClientError::Unexpected(format!("a reply this client can't read: {error}"))));
    }
}

fn deliver(inner: &Inner, subscription_id: u64, item: SubscriptionItem) {
    let full = {
        let channels = inner.subscriptions.lock();
        let Some((channel, sender)) = channels.sender(subscription_id) else { return };
        matches!(sender.try_send(item), Err(flume::TrySendError::Full(_))).then_some(channel)
    };
    if let Some(channel) = full {
        fell_behind(inner, channel);
    }
}
