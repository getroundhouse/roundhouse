#[cfg(feature = "testing")]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::watch;
use tracing::{debug, warn};

use super::ids::TargetId;
use super::known::{Arrived, Known, TargetInfo};
use super::opening::ANSWERED_WITHIN;
use crate::client::{Client, CommandError, Event, Events, SessionId};

/// Watches a tab's page as it attaches: its loads, navigations and dialogs, with the times its network went quiet.
/// Neither command lets a page tell it's watched, as `docs/reference/chrome.md` says.
async fn watch(client: &Client, session: &SessionId) {
    let enabling = client.send("Page.enable", json!({}), Some(session), ANSWERED_WITHIN);
    let events = json!({ "enabled": true });
    let lifecycle = client.send("Page.setLifecycleEventsEnabled", events, Some(session), ANSWERED_WITHIN);
    let (enabled, lifecycle) = tokio::join!(enabling, lifecycle);
    if let Err(error) = enabled.and(lifecycle) {
        debug!(name: "browser.tab.unwatched", %error, "A tab went before its page could be watched");
    }
}

/// What's shared between [`super::Contexts`], its tabs, and the task reading the browser's events.
pub(super) struct Following {
    /// Weak, so nothing here keeps the browser's pipe open once its owner has gone.
    pub(super) client: Weak<Client>,
    pub(super) known: Mutex<Known>,
    /// Told whenever a tab is ready or gone, or the browser has gone.
    pub(super) changed: watch::Sender<()>,
    #[cfg(feature = "testing")]
    pub(super) excess_closed: AtomicUsize,
}

#[derive(Deserialize)]
struct Attached {
    #[serde(rename = "sessionId")]
    session: SessionId,
    #[serde(rename = "targetInfo")]
    info: TargetInfo,
}

#[derive(Deserialize)]
struct Detached {
    #[serde(rename = "sessionId")]
    session: SessionId,
}

/// Reads the browser's events until it's gone. The browser holds each new target until it's told to run, as
/// `Target.setAutoAttach` asked, so a tab is followed before its page runs, and a tab past the limit never runs.
pub(super) async fn follow(following: Arc<Following>, mut events: Events) {
    while let Some(event) = events.recv().await {
        match (&event.session, event.method.as_str()) {
            (None, "Target.attachedToTarget") => attached(&following, event),
            (None, "Target.detachedFromTarget") => detached(&following, event),
            _ => following.known.lock().route(&event),
        }
    }
    following.known.lock().forget_all();
    following.changed.send_replace(());
}

fn attached(following: &Arc<Following>, event: Event) {
    let Attached { session, info } = match serde_json::from_value(event.params) {
        Ok(attached) => attached,
        Err(error) => {
            warn!(name: "browser.attached.unread", %error, "The browser attached to a target it didn't describe");
            return;
        }
    };
    let target = info.target_id.clone();
    let arrived = following.known.lock().arrived(session.clone(), info);
    let following = Arc::clone(following);
    // Apart from the events, which go on arriving while the browser answers.
    tokio::spawn(async move {
        let Some(client) = following.client.upgrade() else { return };
        let settled = match &arrived {
            // Enable Page before letting the tab run so we hear its first dialog. Chrome can wait for the
            // tab to run before answering Page.enable, so send both without waiting for either answer.
            Arrived::Tab => tokio::join!(watch(&client, &session), resume(&client, &session)).1,
            Arrived::Other => resume(&client, &session).await,
            Arrived::PastTheLimit { waiting } => {
                let closed = close_excess_tab(&client, &target, waiting.as_ref()).await;
                #[cfg(feature = "testing")]
                if closed.is_ok() {
                    following.excess_closed.fetch_add(1, Ordering::SeqCst);
                }
                closed
            }
        };
        if let Err(error) = settled {
            debug!(name: "browser.target.unsettled", %error, "A target the browser held went before it was let go");
            return;
        }
        if arrived == Arrived::Tab {
            following.known.lock().resumed(&target);
            following.changed.send_replace(());
        }
    });
}

/// Closing a popup can leave the opening page blocked in `window.open`. The popup's session can already be
/// gone when Chrome answers the close, so release the wait through the opening page's own session.
async fn close_excess_tab(client: &Client, target: &TargetId, waiting: Option<&SessionId>) -> Result<(), CommandError> {
    client.send("Target.closeTarget", json!({ "targetId": target }), None, ANSWERED_WITHIN).await?;
    if let Some(opener) = waiting {
        resume(client, opener).await?;
    }
    Ok(())
}

async fn resume(client: &Client, session: &SessionId) -> Result<(), CommandError> {
    client.send("Runtime.runIfWaitingForDebugger", json!({}), Some(session), ANSWERED_WITHIN).await?;
    Ok(())
}

fn detached(following: &Following, event: Event) {
    let Ok(Detached { session }) = serde_json::from_value(event.params) else { return };
    following.known.lock().detached(&session);
    following.changed.send_replace(());
}
