use std::sync::Arc;

use diagnostics::{Entry, History};
use protocol::client::reader::{Body, Item};
use protocol::client::window::Filter;
use protocol::event::diagnostic::LoginExpiry;
use rusqlite::params;

use super::super::rows::{EventColumns, event_in};
use super::index::{ReaderError, View};
use crate::store::{Columns, StoreError, seq_column};

impl View<'_> {
    /// How the agent's login stood when a request failed. Its whole run says, however little of that a window has.
    pub(super) fn login_expiry(&self, item: &Item) -> Result<Option<LoginExpiry>, ReaderError> {
        let failed = self.filter == Filter::Diagnostics && matches!(item.body, Body::RequestFailed { .. });
        let Some(run) = item.run.filter(|_| failed) else { return Ok(None) };
        let sql = format!(
            "SELECT {}, NULL FROM events INDEXED BY events_by_kind WHERE session_id=? AND kind IN
             ('agent_started','diagnostic') AND seq<? AND run=? AND subagent IS NULL ORDER BY seq",
            EventColumns::ROW
        );
        let mut select = self.db.prepare_cached(&sql)?;
        let chat = &self.document.chat;
        let mut rows = select.query(params![chat.as_str(), seq_column(item.order.id.seq), run.get().cast_signed()])?;
        let mut history = History::default();
        while let Some(row) = rows.next()? {
            let (event, _) = event_in(self.db, chat, row).map_err(|error| {
                if let StoreError::Database(error) = error { error.into() } else { ReaderError::Incomplete }
            })?;
            if let Some(entry) = Entry::recorded(&event) {
                history.record(entry);
            }
        }
        let failure = Entry::from_items(self.document, &[Arc::new(item.clone())]);
        Ok(failure.and_then(|entry| history.record(entry)?.derived))
    }
}
