use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;

use super::following::{Following, follow};
use super::ids::{ContextId, TargetId};
use super::tab::Tab;
use crate::client::{Client, CommandError, Events};

/// Chrome answers these in milliseconds, so one that hasn't by then is stuck.
pub(crate) const ANSWERED_WITHIN: Duration = Duration::from_secs(10);

/// The browser's contexts opened here, and the tabs in each, those its pages open included. Each context keeps its
/// cookies and storage in memory, and refuses every download.
#[derive(Clone)]
pub struct Contexts {
    following: Arc<Following>,
}

#[derive(Debug, thiserror::Error)]
pub enum TabError {
    #[error(transparent)]
    Command(#[from] CommandError),
    /// Its context was closed, here or by the browser going.
    #[error("the tab's context is closed")]
    Closed,
    #[error("the browser didn't let the tab run within {0:?}")]
    NotRun(Duration),
}

impl Contexts {
    /// Reads the browser's `events` from now on, which nothing else may, and has the browser hold each new target, such
    /// as a tab a page opens, until it's followed.
    pub async fn follow(client: &Arc<Client>, events: Events) -> Result<Self, CommandError> {
        let following = Arc::new(Following {
            client: Arc::downgrade(client),
            known: Mutex::default(),
            changed: watch::channel(()).0,
            #[cfg(feature = "testing")]
            excess_closed: std::sync::atomic::AtomicUsize::new(0),
        });
        tokio::spawn(follow(Arc::clone(&following), events));
        let holding = json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true });
        client.send("Target.setAutoAttach", holding, None, ANSWERED_WITHIN).await?;
        Ok(Self { following })
    }

    /// A new context, with no cookies, whose downloads are refused, so a page can't write to the hub's disk.
    pub async fn open(&self) -> Result<ContextId, CommandError> {
        let made = self.send("Target.createBrowserContext", json!({})).await?;
        let context: ContextId = answered(made, "browserContextId", "Target.createBrowserContext")?;
        self.following.known.lock().opened(context.clone());
        let refused = json!({ "behavior": "deny", "browserContextId": context });
        if let Err(e) = self.send("Browser.setDownloadBehavior", refused).await {
            let _ = self.close(&context).await;
            return Err(e);
        }
        Ok(context)
    }

    /// Closes `context` and its tabs, and with them everything it kept.
    pub async fn close(&self, context: &ContextId) -> Result<(), CommandError> {
        self.following.known.lock().closed(context);
        self.send("Target.disposeBrowserContext", json!({ "browserContextId": context })).await.map(|_| ())
    }

    /// A tab in `context`, in a new window, which a headless browser needs for a page in any context but the default.
    /// It counts against the context's tabs, and is opened whatever their number.
    pub async fn open_tab(&self, context: &ContextId) -> Result<Tab, TabError> {
        if !self.following.known.lock().is_open(context) {
            return Err(TabError::Closed);
        }
        let opening = json!({ "url": "about:blank", "browserContextId": context, "newWindow": true });
        let made = self.send("Target.createTarget", opening).await?;
        let target: TargetId = answered(made, "targetId", "Target.createTarget")?;
        let mut changed = self.following.changed.subscribe();
        let until = Instant::now() + ANSWERED_WITHIN;
        loop {
            {
                let known = self.following.known.lock();
                if let Some(seen) = known.tab(&target) {
                    return Ok(Tab::new(seen, Arc::clone(&self.following)));
                }
                if !known.is_open(context) {
                    return Err(TabError::Closed);
                }
            }
            match tokio::time::timeout_at(until, changed.changed()).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => return Err(TabError::Closed),
                Err(_) => return Err(TabError::NotRun(ANSWERED_WITHIN)),
            }
        }
    }

    /// Its tabs, in the order they opened, those its pages opened included.
    pub fn tabs(&self, context: &ContextId) -> Vec<Tab> {
        let seen = self.following.known.lock().tabs_in(context);
        seen.into_iter().map(|seen| Tab::new(seen, Arc::clone(&self.following))).collect()
    }

    /// `None` once it has closed.
    pub fn tab(&self, target: &TargetId) -> Option<Tab> {
        let seen = self.following.known.lock().tab(target);
        seen.map(|seen| Tab::new(seen, Arc::clone(&self.following)))
    }

    #[cfg(feature = "testing")]
    pub fn excess_tabs_closed(&self) -> usize {
        self.following.excess_closed.load(std::sync::atomic::Ordering::SeqCst)
    }

    async fn send(&self, method: &str, params: Value) -> Result<Value, CommandError> {
        let client = self.following.client.upgrade().ok_or(CommandError::Closed)?;
        client.send(method, params, None, ANSWERED_WITHIN).await
    }
}

/// The ID the browser answered `method` with, in `field`.
fn answered<T: serde::de::DeserializeOwned>(mut answer: Value, field: &str, method: &str) -> Result<T, CommandError> {
    serde_json::from_value(answer[field].take()).map_err(|_| CommandError::Unexpected { method: method.to_string() })
}
