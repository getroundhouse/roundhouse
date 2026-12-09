use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use crate::client::CommandError;
use crate::contexts::Tab;

const READING: &str = include_str!("reading.js");

/// How a page's text gives each link's address, which the caller decides, since it decides how much text an agent is
/// given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The most characters of an address, past which it's cut and ends with `…`. One on the page's site is given as
    /// its path, with its query and fragment, before it's cut.
    pub longest_address: usize,
}

/// What the page a tab shows says, read in it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Read {
    /// The document's, which for a page that failed to load is Chrome's error page.
    pub(crate) address: String,
    pub(crate) title: String,
    /// As a person reads it, a line for each block, with each link as `[its text](its address)`, given as
    /// [`Reading`] says.
    pub(crate) text: String,
    /// The main document's HTTP status, or 0 where Chrome doesn't say, as for a page that wasn't fetched.
    pub(crate) status: u16,
    /// The page looks like a check that a person is there, such as Cloudflare's "Just a moment", which goes once it's
    /// passed.
    pub(crate) challenge: bool,
    /// The page says this browser was refused, such as "Access denied".
    pub(crate) refused: bool,
}

impl Tab {
    /// What the page says now, or `None` if a dialog holds it, which nothing run in the page gets past.
    pub(crate) async fn read(&self, reading: Reading, until: Instant) -> Result<Option<Read>, CommandError> {
        const METHOD: &str = "Runtime.evaluate";
        let expression = format!("({READING})({})", reading.longest_address);
        let reading = json!({ "expression": expression, "returnByValue": true });
        let Some(mut read) = self.unless_dialog(self.send_by(METHOD, reading, until)).await? else { return Ok(None) };
        serde_json::from_value(read["result"]["value"].take())
            .map(Some)
            .map_err(|_| CommandError::Unexpected { method: METHOD.to_string() })
    }

    /// What `doing` answers, unless the tab's page has a dialog open, or opens one first, which holds the page until
    /// it's answered, so `doing` wouldn't answer meanwhile.
    pub(crate) async fn unless_dialog<T>(
        &self,
        doing: impl Future<Output = Result<T, CommandError>>,
    ) -> Result<Option<T>, CommandError> {
        let mut page = self.page();
        // A tab that has gone opens no dialog, and what's sent to it fails.
        let opened = async {
            if page.wait_for(|state| state.dialog.is_some()).await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            biased;
            () = opened => Ok(None),
            done = doing => done.map(Some),
        }
    }
}
