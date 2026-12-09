use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::arriving::{Acted, Load};
use super::reading::Reading;
use crate::client::CommandError;
use crate::contexts::Tab;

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

impl Tab {
    /// Opens `url` in the tab, and waits for it as [`Tab::arrival`] does. Whether the address may be opened is the
    /// caller's to decide, since Chrome opens anything, a file of the machine's included.
    pub async fn navigate(&self, url: &str, reading: Reading, until: Instant) -> Result<Acted, CommandError> {
        self.following(until, async || {
            let before = self.before().await?;
            // A page that asks before it's left holds this with a `beforeunload` dialog.
            let sent = self.unless_dialog(self.send_by("Page.navigate", json!({ "url": url }), until)).await?;
            if let Some(error) = sent.as_ref().and_then(|sent| sent["errorText"].as_str()) {
                return self.acted(&before, Load::Failed(error.to_string()), None, None).await;
            }
            self.arrival(&before, reading, until).await
        })
        .await
    }

    /// The page before the one the tab shows, if it has one.
    pub async fn previous(&self, until: Instant) -> Result<Option<HistoryEntry>, CommandError> {
        const METHOD: &str = "Page.getNavigationHistory";
        let said = self.send_by(METHOD, json!({}), until).await?;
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
            self.unless_dialog(going).await?;
            self.arrival(&before, reading, until).await
        })
        .await
    }
}
