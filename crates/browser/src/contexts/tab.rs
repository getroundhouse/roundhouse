use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

use super::following::Following;
use super::ids::{ContextId, TargetId};
use super::known::Seen;
use super::opening::ANSWERED_WITHIN;
use crate::client::{CommandError, Event};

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
        self.seen.by_page
    }

    /// Sends `method` to the tab, and returns what it answered, or fails once `limit` passes.
    pub async fn send(&self, method: &str, params: Value, limit: Duration) -> Result<Value, CommandError> {
        let client = self.following.client.upgrade().ok_or(CommandError::Closed)?;
        client.send(method, params, Some(&self.seen.session), limit).await
    }

    /// A PNG, rather than a JPEG, so text in it stays sharp for an agent to read.
    pub async fn screenshot(&self) -> Result<Screenshot, CommandError> {
        const METHOD: &str = "Page.captureScreenshot";
        let taken = self.send(METHOD, json!({ "format": "png" }), DRAWN_WITHIN).await?;
        let png = taken["data"].as_str().and_then(|data| STANDARD.decode(data).ok());
        png.map(|png| Screenshot { png }).ok_or_else(|| CommandError::Unexpected { method: METHOD.to_string() })
    }

    pub async fn showing(&self) -> Result<Showing, CommandError> {
        const METHOD: &str = "Target.getTargetInfo";
        let client = self.following.client.upgrade().ok_or(CommandError::Closed)?;
        let mut said = client.send(METHOD, json!({ "targetId": self.seen.target }), None, ANSWERED_WITHIN).await?;
        serde_json::from_value(said["targetInfo"].take())
            .map_err(|_| CommandError::Unexpected { method: METHOD.to_string() })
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
