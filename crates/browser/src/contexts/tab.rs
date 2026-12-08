use std::fmt;
use std::sync::Arc;
use std::time::Duration;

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
