use std::time::Instant;

use client_core::{Subscription, SubscriptionItem};
use protocol::client::HubNotice;
use protocol::model::{Session, Workspace};

use super::TIMEOUT;

pub(crate) fn next_notice(feed: &Subscription, what: &str) -> HubNotice {
    next_notice_of(feed, what, |_| true)
}

/// Passes over the notices the hub sends whenever their own work gets there, such as of the GitHub login found on the
/// local provider's machine.
pub(crate) fn next_notice_of(feed: &Subscription, what: &str, waited_for: impl Fn(&HubNotice) -> bool) -> HubNotice {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let wait = deadline.saturating_duration_since(Instant::now());
        match feed.items.recv_timeout(wait) {
            Ok(SubscriptionItem::Notice(notice)) if waited_for(&notice) => return *notice,
            Ok(_) => {}
            Err(e) => panic!("timed out waiting for {what}: {e}"),
        }
    }
}

pub(crate) fn workspace_of(notice: HubNotice) -> Workspace {
    match notice {
        HubNotice::Workspace(workspace) => workspace,
        other => panic!("waited for a workspace's notice, and the feed sent {other:?}"),
    }
}

pub(crate) fn session_of(notice: HubNotice) -> Session {
    match notice {
        HubNotice::Session(session) => session,
        other => panic!("waited for a chat's notice, and the feed sent {other:?}"),
    }
}
