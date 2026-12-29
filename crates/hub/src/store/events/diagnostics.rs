use diagnostics::{Entry, History};
use protocol::event::EventBody;
use protocol::model::{Seq, SessionId};
use rusqlite::params;

use super::rows::{EventColumns, event_in};
use crate::store::{Columns, Store, StoreError, lock, seq_column};

impl Store {
    /// Bound each hold of the shared reader. A snapshot skips message bodies entirely except
    /// for delivery, lifecycle, title and failure evidence. Never fetch the raw provider log.
    pub(crate) fn diagnostics(
        &self,
        id: &SessionId,
        through: Seq,
        mut visit: Option<&mut dyn FnMut(Entry, EventBody)>,
    ) -> Result<History, StoreError> {
        let mut history = History::default();
        let restriction = if visit.is_some() {
            ""
        } else {
            "AND subagent IS NULL AND kind IN ('diagnostic','agent_started','agent_exited','user_prompt',
            'prompt_taken','prompt_dropped','prompt_unconfirmed','request_failed','turn_ended',
            'chat_title_checked','workspace_title_checked')"
        };
        let sql = format!(
            "SELECT {}, NULL FROM events WHERE session_id=?1 AND seq>?2 AND seq<=?3 {restriction} ORDER BY seq LIMIT 128",
            EventColumns::ROW
        );
        let mut last = Seq::default();
        while last < through {
            let conn = lock(&self.reader);
            let mut stmt = conn.prepare_cached(&sql)?;
            let mut rows = stmt.query(params![id.as_str(), seq_column(last), seq_column(through)])?;
            let start = last;
            while let Some(row) = rows.next()? {
                let event = event_in(&conn, id, row)?.0;
                last = event.seq;
                if let Some(entry) = Entry::recorded(&event).and_then(|e| history.record(e))
                    && let Some(visit) = visit.as_deref_mut()
                {
                    visit(entry, event.body);
                }
            }
            if last == start {
                break;
            }
        }
        Ok(history)
    }
}
