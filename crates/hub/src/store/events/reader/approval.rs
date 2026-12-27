use hub_transcript::reader::{Input, full_item};
use protocol::client::reader::{Delivery, Item, ItemId, Order};
use protocol::event::EventBody;
use protocol::model::{Seq, SessionId};
use rusqlite::params;

use super::super::rows::{EventColumns, event_in};
use crate::store::{Columns, Scan, Store, StoreError};

impl Store {
    pub(crate) fn approval_item(&self, session: &SessionId, seq: Seq, scan: &Scan) -> Result<Option<Item>, StoreError> {
        let Ok(number) = i64::try_from(seq.get()) else { return Ok(None) };
        let db = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let sql = format!(
            "SELECT {}, NULL FROM events WHERE session_id=? AND seq=? AND kind='approval_requested'",
            EventColumns::ROW
        );
        let mut stmt = db.prepare_cached(&sql)?;
        let mut rows = stmt.query(params![session.as_str(), number])?;
        let Some(row) = rows.next()? else { return Ok(None) };
        let (event, _) = event_in(&db, session, row)?;
        let EventBody::ApprovalRequested { .. } = &event.body else { return Ok(None) };
        let input = Input {
            event: &event.body,
            order: Order { position: event.place, id: ItemId { seq, member: 0 } },
            run: event.run,
            recorded_at_ms: event.ts_ms,
            timing: event.timing,
            interaction: event.interaction,
            agent: event.answered_by,
            place: event.place,
            delivery: Delivery::Unreported,
            preview: None,
            paired: None,
        };
        Ok(full_item(input, &[]))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use protocol::client::reader::{Body, Document};
    use protocol::client_to_hub::RPC_TIMEOUT;
    use protocol::fixtures::events::user_prompt;
    use protocol::fixtures::{approval_request, cancelled, plan};

    use super::*;
    use crate::store::tests::store_with_session;

    #[test]
    fn an_approval_lookup_reads_only_the_requested_sequence_even_when_the_id_is_reused() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let doc = Document { chat: "s".into(), child: None };
        let request = approval_request("a", plan(&"step ".repeat(4000)));
        let again = approval_request("a", plan("new plan"));
        let log = [(1, user_prompt("plan")), (2, request.into()), (3, cancelled("a")), (4, again.into())];
        let events = store.seed_events(&doc.chat, &log).unwrap();
        let asked = &events[1];
        store.writer.lock().execute("UPDATE events SET body='unreadable' WHERE seq<>?", [asked.seq.get()]).unwrap();
        let until = Arc::new(Instant::now() + RPC_TIMEOUT);
        let read = |seq| store.approval_item(&doc.chat, seq, &Scan::new(&until)).unwrap();

        let item = read(asked.seq).unwrap();
        assert_eq!(item.order.id, ItemId { seq: asked.seq, member: 0 });
        assert_eq!(item.place, asked.place);
        let EventBody::ApprovalRequested { approval_id, request, about, asked_by } = asked.body.clone() else {
            unreachable!()
        };
        let tool_use_id = about.tool_use_id().cloned();
        assert_eq!(item.body, Body::ApprovalRequested { approval_id, request, tool_use_id, asked_by });
        assert!(item.approval.is_none());
        for seq in [Seq::default(), events[0].seq, events[2].seq, events[3].seq.next(), Seq::new(u64::MAX)] {
            assert_eq!(read(seq), None);
        }
    }
}
