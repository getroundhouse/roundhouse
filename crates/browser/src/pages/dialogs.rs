use serde_json::json;
use tokio::time::Instant;

use super::arriving::{Acted, AfterAction};
use super::settling::waited;
use crate::client::CommandError;
use crate::contexts::Tab;

impl Tab {
    /// Accepts the dialog the page has open, as its OK does, or dismisses it, as its Cancel does, with `prompt_text`
    /// in a prompt's field, and says what that did. `None` if no dialog is open.
    pub async fn answer_dialog(
        &self,
        accept: bool,
        prompt_text: Option<&str>,
        after: AfterAction,
        until: Instant,
    ) -> Result<Option<Acted>, CommandError> {
        if self.dialog().is_none() {
            return Ok(None);
        }
        // Its requests are followed only if they were as the dialog opened, as they are for an action's.
        self.following(until, async || {
            let before = self.before().await?;
            let mut answering = json!({ "accept": accept });
            if let Some(text) = prompt_text {
                answering["promptText"] = json!(text);
            }
            let limit = until.saturating_duration_since(Instant::now());
            self.send("Page.handleJavaScriptDialog", answering, limit).await?;
            // So one the page opens next is told from this one.
            waited(&mut self.page(), until, |state| state.dialog.is_none()).await;
            Ok(Some(self.after_acting(&before, after, until).await?))
        })
        .await
    }
}
