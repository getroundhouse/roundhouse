use protocol::model::{Seq, SessionId};
use protocol::tail::Tail;
use rusqlite::OptionalExtension;

use super::rows::{EventColumns, event_in};
use crate::store::{Columns, OneValue, Store, StoreError, lock, seq_of};

impl Store {
    /// The end of the chat's log, and what its newest run has yet to finish as far as the log says, such as a
    /// compaction or subagents in the background. The worker says what the run is writing.
    pub(crate) fn unfinished(&self, session: &SessionId) -> Result<(Seq, Tail), StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let end = tx
            .prepare_cached("SELECT last_seq FROM chats WHERE id = ?")?
            .query_row([session.as_str()], |row| seq_of(row, OneValue))
            .optional()?;
        let end = end.ok_or_else(|| StoreError::NotFound { kind: "session", id: session.to_string() })?;
        // An answer also ends a compaction whose end never came. The end of the turn is soon enough here, since
        // reading every answer isn't.
        let sql = format!(
            "SELECT {}, NULL FROM events INDEXED BY events_by_kind WHERE session_id = ?1
             AND kind IN ('subagent_started','subagent_ended','compaction_asked','agent_compacting','agent_compacted',
                          'prompt_dropped','turn_ended')
             AND seq > coalesce((SELECT max(seq) FROM events INDEXED BY events_by_kind
                                 WHERE session_id = ?1 AND kind = 'agent_exited'), 0)
             ORDER BY seq",
            EventColumns::ROW
        );
        let mut tail = Tail::default();
        let mut statement = tx.prepare_cached(&sql)?;
        let mut rows = statement.query([session.as_str()])?;
        while let Some(row) = rows.next()? {
            let (event, _) = event_in(&tx, session, row)?;
            tail.on_event(event.seq, event.run, &event.body);
        }
        Ok((end, tail))
    }
}

#[cfg(test)]
mod tests {
    use protocol::event::{EventBody, ExitReason};
    use protocol::fixtures;
    use protocol::model::RunId;

    use crate::store::tests::store_with_session;

    #[test]
    fn a_chat_taken_up_again_knows_what_its_run_has_yet_to_finish() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let append = |run, body: &EventBody| store.append(&"s".into(), Some(RunId::new(run)), body).unwrap().event.seq;
        append(1, &fixtures::subagent_started("before", true));
        let exited =
            EventBody::AgentExited { code: None, signal: None, reason: ExitReason::Requested, stderr_tail: vec![] };
        append(1, &exited);
        append(2, &fixtures::subagent_started("ended", true));
        append(2, &fixtures::subagent_started("going", true));
        append(2, &fixtures::events::subagent_ended("ended", "Done", 10));
        let last = append(2, &EventBody::AgentCompacting { written_chars: Some(40) });

        let (end, tail) = store.unfinished(&"s".into()).unwrap();

        assert_eq!(end, last);
        assert_eq!(tail.in_background.iter().map(|b| b.subagent.as_str()).collect::<Vec<_>>(), ["going"]);
        assert_eq!(tail.compacting.and_then(|compacting| compacting.written_chars), Some(40));
    }
}
