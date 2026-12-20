use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::arriving::{Acted, Load};
use super::reading::Reading;
use crate::client::CommandError;
use crate::contexts::{Tab, unless_dialog};
use crate::openable::Openable;

/// A page the tab showed before the one it shows, which going back returns to.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct HistoryEntry {
    id: i64,
    pub url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct History {
    current_index: usize,
    entries: Vec<HistoryEntry>,
}

/// What Chrome has confirmed about the destination before the tab hears its navigation events.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Navigation {
    NewDocument,
    MayStayInPlace,
}

impl Tab {
    /// Opens `to` in the tab, and waits for it as [`Tab::arrival`] does.
    pub async fn navigate(&self, to: &Openable, reading: Reading, until: Instant) -> Result<Acted, CommandError> {
        self.following(until, async || {
            let before = self.before().await?;
            // A page that asks before it's left holds this with a `beforeunload` dialog.
            let sent = unless_dialog(self.send_by("Page.navigate", json!({ "url": to.as_str() }), until).await)?;
            if let Some(error) = sent.as_ref().and_then(|sent| sent["errorText"].as_str()) {
                return self.acted(&before, Load::Failed(error.to_string()), None, None).await;
            }
            // Chrome gives a loader ID only for a new document. Its reply can reach us before the tab
            // hears Page.frameNavigated, even when the new page's text is already visible.
            let navigation = if sent.is_some_and(|reply| reply["loaderId"].is_string()) {
                Navigation::NewDocument
            } else {
                Navigation::MayStayInPlace
            };
            self.arrival(&before, navigation, reading, until).await
        })
        .await
    }

    /// The page before the one the tab shows, if it has one.
    pub async fn previous(&self, until: Instant) -> Result<Option<HistoryEntry>, CommandError> {
        const METHOD: &str = "Page.getNavigationHistory";
        let said = self.send(METHOD, json!({}), until.saturating_duration_since(Instant::now())).await?;
        let mut history: History =
            serde_json::from_value(said).map_err(|_| CommandError::Unexpected { method: METHOD.to_string() })?;
        let at = history.current_index.checked_sub(1);
        Ok(at.filter(|at| *at < history.entries.len()).map(|at| history.entries.swap_remove(at)))
    }

    /// Goes back to `entry`, which [`Tab::previous`] gave, and waits for it as [`Tab::arrival`] does.
    pub async fn go_back_to(
        &self,
        entry: &HistoryEntry,
        reading: Reading,
        until: Instant,
    ) -> Result<Acted, CommandError> {
        self.following(until, async || {
            let before = self.before().await?;
            let going = self.send_by("Page.navigateToHistoryEntry", json!({ "entryId": entry.id }), until);
            unless_dialog(going.await)?;
            self.arrival(&before, Navigation::MayStayInPlace, reading, until).await
        })
        .await
    }
}
