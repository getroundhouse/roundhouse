use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::watch;
use tracing::{debug, warn};

use super::known::{Arrived, Known, TargetInfo};
use super::opening::ANSWERED_WITHIN;
use crate::client::{Client, Event, Events, SessionId};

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
        // Sent before it's let run, so Chrome takes them first, since a dialog its page opens before `Page` is enabled
        // is never told, and holds `Page.enable` until it's answered. They're answered together, since Chrome answers
        // `Page.enable` in a tab a page opened only once it runs.
        let watched = async {
            if arrived == Arrived::Tab {
                watch(&client, &session).await;
            }
        };
        let settling = async {
            let running = client.send("Runtime.runIfWaitingForDebugger", json!({}), Some(&session), ANSWERED_WITHIN);
            match arrived {
                Arrived::Tab | Arrived::Other => running.await.map(|_| ()),
                // Closed before it's let run, so it never loads. A page that opened it with an opener waits for it to
                // run, closed or not, so it's let run too, after, which its session may already have gone for.
                Arrived::PastTheLimit => {
                    let closing =
                        client.send("Target.closeTarget", json!({ "targetId": target }), None, ANSWERED_WITHIN);
                    tokio::join!(closing, running).0.map(|_| ())
                }
            }
        };
        let ((), settled) = tokio::join!(watched, settling);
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

fn detached(following: &Following, event: Event) {
    let Ok(Detached { session }) = serde_json::from_value(event.params) else { return };
    following.known.lock().detached(&session);
    following.changed.send_replace(());
}
