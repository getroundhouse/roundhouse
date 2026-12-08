use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;
use tokio::time::Instant;

use super::following::Following;
use super::ids::{ContextId, TargetId};
use super::known::Seen;
use super::numbers::Numbers;
use super::opening::ANSWERED_WITHIN;
use super::page_state::{Dialog, PageState};
use crate::client::{Client, CommandError, Event, SessionId};

/// What the browser says of one tab, in the order it says it, ending once the tab has gone. Nothing holds it back, so
/// whoever has it reads it, or drops it.
pub type TabEvents = UnboundedReceiver<Event>;

/// Chrome draws a large page in about a second, so one that hasn't drawn by then is stuck.
const DRAWN_WITHIN: Duration = Duration::from_secs(20);

/// What fits in a tab's window as it shows, as a PNG.
pub struct Screenshot {
    pub png: Vec<u8>,
}

/// What a tab says of the page it shows.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Showing {
    pub title: String,
    #[serde(rename = "url")]
    pub address: String,
}

/// A tab in a context, which a page may have opened. It's held as an ID, so it stays the same tab however it's
/// cloned, and once the tab has closed, what's sent to it fails.
#[derive(Clone)]
pub struct Tab {
    seen: Seen,
    following: Arc<Following>,
}

impl Tab {
    pub(super) fn new(seen: Seen, following: Arc<Following>) -> Self {
        Self { seen, following }
    }

    pub fn target(&self) -> &TargetId {
        &self.seen.target
    }

    pub fn context(&self) -> &ContextId {
        &self.seen.context
    }

    /// Whether a page opened it, rather than [`super::Contexts::open_tab`].
    pub fn opened_by_page(&self) -> bool {
        self.seen.opener.is_some()
    }

    /// Sends `method` to the tab, and returns what it answered, or fails once `limit` passes.
    pub async fn send(&self, method: &str, params: Value, limit: Duration) -> Result<Value, CommandError> {
        let client = self.following.client.upgrade().ok_or(CommandError::Closed)?;
        client.send(method, params, Some(&self.seen.session), limit).await
    }

    /// Sends `method` to the tab, and returns what it answered, or fails once `until` passes.
    pub(crate) async fn send_by(&self, method: &str, params: Value, until: Instant) -> Result<Value, CommandError> {
        let client = self.client()?;
        client.send(method, params, Some(&self.seen.session), until.saturating_duration_since(Instant::now())).await
    }

    pub(crate) fn client(&self) -> Result<Arc<Client>, CommandError> {
        self.following.client.upgrade().ok_or(CommandError::Closed)
    }

    pub(crate) fn session(&self) -> &SessionId {
        &self.seen.session
    }

    /// What's known of the page it shows, as it changes. One that ends at once is of a tab that has gone.
    pub(crate) fn page(&self) -> watch::Receiver<PageState> {
        let known = self.following.known.lock().page(&self.seen.target);
        known.unwrap_or_else(|| watch::channel(PageState::default()).1)
    }

    /// The dialog its page has open, which holds the page until it's answered.
    pub fn dialog(&self) -> Option<Dialog> {
        self.page().borrow().dialog.clone()
    }

    /// `None` once the tab has gone.
    pub(crate) fn with_numbers<T>(&self, numbering: impl FnOnce(&mut Numbers) -> T) -> Option<T> {
        self.following.known.lock().numbers(&self.seen.target).map(numbering)
    }

    /// The tabs of its context, those its pages opened included.
    pub(crate) fn beside(&self) -> Vec<Tab> {
        let seen = self.following.known.lock().tabs_in(&self.seen.context);
        seen.into_iter().map(|seen| Tab::new(seen, Arc::clone(&self.following))).collect()
    }

    /// A PNG, rather than a JPEG, so text in it stays sharp for an agent to read. `None` if a dialog holds the page,
    /// which Chrome doesn't draw past.
    pub async fn screenshot(&self) -> Result<Option<Screenshot>, CommandError> {
        const METHOD: &str = "Page.captureScreenshot";
        let Some(taken) = self.unless_dialog(self.send(METHOD, json!({ "format": "png" }), DRAWN_WITHIN)).await? else {
            return Ok(None);
        };
        let png = taken["data"].as_str().and_then(|data| STANDARD.decode(data).ok());
        let screenshot = png.map(|png| Screenshot { png });
        screenshot.map(Some).ok_or_else(|| CommandError::Unexpected { method: METHOD.to_string() })
    }

    pub async fn showing(&self) -> Result<Showing, CommandError> {
        const METHOD: &str = "Target.getTargetInfo";
        let client = self.following.client.upgrade().ok_or(CommandError::Closed)?;
        let mut said = client.send(METHOD, json!({ "targetId": self.seen.target }), None, ANSWERED_WITHIN).await?;
        serde_json::from_value(said["targetInfo"].take())
            .map_err(|_| CommandError::Unexpected { method: METHOD.to_string() })
    }

    /// Forgets the requests its page has open, as following them begins again, since one begun before says nothing
    /// of what's done since, and may never be said to end.
    pub(crate) fn forget_requests(&self) {
        self.following.known.lock().forget_requests(&self.seen.target);
    }

    /// What the tab says from now on, such as the events of a domain once it's enabled.
    pub fn events(&self) -> TabEvents {
        self.following.known.lock().listen(&self.seen.target)
    }

    pub async fn close(&self) -> Result<(), CommandError> {
        let client = self.following.client.upgrade().ok_or(CommandError::Closed)?;
        let closing = json!({ "targetId": self.seen.target });
        client.send("Target.closeTarget", closing, None, ANSWERED_WITHIN).await.map(|_| ())
    }
}

impl fmt::Debug for Tab {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Tab").field(&self.seen).finish()
    }
}

impl PartialEq for Tab {
    fn eq(&self, other: &Self) -> bool {
        self.seen.target == other.seen.target
    }
}

impl Eq for Tab {}
