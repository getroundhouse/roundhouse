use protocol::client::transcripts::OutlineChange;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{CompactionLine, PromptLine, Seq, SessionId, SettledAt};
use rusqlite::params;

use super::super::rows::{EventColumns, event_in};
use super::batch::STORED_LIMIT;
use crate::store::{ByColumn, Columns, Scan, Store, StoreError, seq_column};

impl Store {
    pub(crate) fn outline_changes(
        &self,
        session: &SessionId,
        after: Seq,
        last: Seq,
        scan: &Scan,
    ) -> Result<(Vec<OutlineChange>, Seq), StoreError> {
        let through = Seq::new(after.get().saturating_add(256)).min(last);
        let db = self.reader_for(scan).ok_or(StoreError::OutlineLimit)?;
        // Sort only the matching keys. Even a single pasted prompt can exceed the batch budget.
        let sql = format!(
            "SELECT {}, NULL FROM events WHERE session_id=?1 AND subagent IS NULL AND seq IN (
                SELECT seq FROM events INDEXED BY events_by_kind
                WHERE session_id=?1 AND seq>?2 AND seq<=?3 AND kind IN
                ('user_prompt','prompt_taken','prompt_dropped','prompt_unconfirmed','agent_compacted','turn_ended',
                 'compaction_asked')
            ) ORDER BY seq",
            EventColumns::ROW
        );
        let mut stmt = db.prepare_cached(&sql)?;
        let mut rows = stmt.query(params![session.as_str(), seq_column(after), seq_column(through)])?;
        let mut changes = Vec::new();
        let mut remaining = STORED_LIMIT;
        let mut read = after;
        while let Some(row) = rows.next()? {
            if !scan.active() {
                return Err(StoreError::OutlineLimit);
            }
            if let rusqlite::types::ValueRef::Text(body) = row.borrowed_at(EventColumns::at(0).body)? {
                if read > after && body.len() > remaining {
                    return Ok((changes, read));
                }
                remaining = remaining.saturating_sub(body.len());
            }
            let (event, _) = event_in(&db, session, row)?;
            read = event.seq;
            changes.extend(change(event));
        }
        Ok((changes, through))
    }
}

fn change(event: SessionEvent) -> Option<OutlineChange> {
    let seq = event.seq;
    if let Some((prompt, at)) = SettledAt::of(&event) {
        return Some(OutlineChange::Settled { prompt, at });
    }
    if let EventBody::UserPrompt { ref client_msg_id, .. } = event.body {
        return Some(OutlineChange::Prompt { line: PromptLine::of(&event)?, client_msg_id: client_msg_id.clone() });
    }
    if let EventBody::CompactionAsked { client_msg_id, .. } = event.body {
        return Some(OutlineChange::CompactionAsked { seq, client_msg_id: client_msg_id? });
    }
    if let EventBody::TurnEnded { .. } = event.body {
        return Some(OutlineChange::TurnEnded { seq });
    }
    CompactionLine::of(&event).map(OutlineChange::Compaction)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use protocol::client_to_hub::INITIAL_READ;
    use protocol::fixtures::events::{taken, text, user_prompt};

    use super::*;
    use crate::store::tests::store_with_session;

    #[test]
    fn a_bounded_read_advances_over_a_gap_and_resumes_at_the_next_save() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let session = "s".into();
        let mut events = vec![(1, user_prompt("Start")), (2, user_prompt("Later"))];
        events.extend((3..=258).map(|n| (n, text("m", "Work"))));
        events.push((259, taken(Seq::FIRST)));
        events.push((260, EventBody::PromptUnconfirmed { prompt: Seq::new(2), withdrawn: false }));
        let saved = store.seed_events(&session, &events).unwrap();
        let last = saved.last().unwrap();
        let until = Arc::new(Instant::now() + INITIAL_READ);
        let read = |after| store.outline_changes(&session, after, last.seq, &Scan::new(&until)).unwrap();

        let (empty, through) = read(Seq::new(2));
        assert!(empty.is_empty());
        assert_eq!(through, Seq::new(258));
        let (changes, through) = read(through);
        assert_eq!(through, last.seq);
        let settled = saved.iter().filter_map(SettledAt::of).map(|(prompt, at)| OutlineChange::Settled { prompt, at });
        assert!(changes.into_iter().eq(settled));
    }
}
