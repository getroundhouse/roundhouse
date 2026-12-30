use std::collections::HashMap;

use protocol::model::AccountId;

use super::super::{ByColumn, Columns, Store, StoreError, columns, lock};

impl Store {
    /// Automatic shares an account across open chats with a pending prompt, a live turn or a Stop in progress.
    pub(crate) fn at_work_on_accounts(&self) -> Result<HashMap<AccountId, usize>, StoreError> {
        columns! { struct AtWork { account_id, chats = "count(*)" } }
        let c = AtWork::at(0);
        let reader = lock(&self.reader);
        let mut query = reader.prepare_cached(&format!(
            "SELECT {} FROM chats c JOIN chat_execution a ON a.chat_id=c.id
             JOIN scheduled_sessions s ON s.session_id=c.id
             WHERE account_source='hub' AND account_id IS NOT NULL AND c.closed_at_ms IS NULL
               AND CASE json_extract(s.control,'$.state')
                 WHEN 'stopped' THEN 0
                 WHEN 'stopping' THEN json_extract(s.control,'$.failed') IS NULL
                 ELSE json_extract(s.execution,'$.foreground.state') != 'idle'
                   OR EXISTS(SELECT 1 FROM scheduled_prompts WHERE session_id=c.id AND json_extract(disposition,'$.state')='pending')
               END
             GROUP BY account_id", AtWork::LIST))?;
        let rows =
            query.query_map([], |row| Ok((AccountId::from(row.at::<String>(c.account_id)?), row.at(c.chats)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
