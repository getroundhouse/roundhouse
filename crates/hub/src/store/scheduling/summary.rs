use protocol::model::SessionId;
use rusqlite::{Transaction, params};

use super::super::{StoreError, text_of};
use crate::scheduling::SavedSession;

/// Puts what the schedule says in the chat's own record, for lists and tools. One that says the same as before leaves
/// the record's revision alone.
pub(super) fn project_on(tx: &Transaction<'_>, session: &SessionId, saved: &SavedSession) -> Result<(), StoreError> {
    let summary = saved.summary();
    tx.prepare_cached(
        "UPDATE chats SET status = ?2, background_tasks = ?3, queued = ?4, queue_held = ?5, untaken = ?6
         WHERE id = ?1 AND (status, background_tasks, queued, queue_held, untaken) IS NOT (?2, ?3, ?4, ?5, ?6)",
    )?
    .execute(params![
        session.as_str(),
        text_of(&summary.status),
        serde_json::to_string(&summary.tasks)?,
        serde_json::to_string(&summary.queued)?,
        summary.queue_held,
        serde_json::to_string(&summary.untaken)?,
    ])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use hub_scheduling::testing::submission;
    use protocol::fixtures::events::text;
    use protocol::model::{Seq, Session, SessionStatus, StoppedBy};

    use super::super::Schedule;
    use crate::scheduling::Timing;
    use crate::store::Store;
    use crate::store::tests::store_with_session;

    fn record(store: &Store) -> Session {
        store.get_session(&"s".into()).unwrap().session
    }

    #[test]
    fn the_chats_record_follows_its_schedule_and_keeps_its_revision_when_that_says_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let mut chat = Schedule::new("s".into());
        store.submit_prompt(&mut chat, &submission("now", Timing::Now)).unwrap();
        store.submit_prompt(&mut chat, &submission("later", Timing::Later)).unwrap();

        let sent = record(&store);
        let queued: Vec<_> = sent.queued.iter().map(|prompt| prompt.client_msg_id.as_str()).collect();
        assert_eq!(
            (sent.status, sent.untaken.as_deref(), &queued[..]),
            (SessionStatus::Running, Some(&[Seq::FIRST][..]), &["later"][..])
        );
        assert!(!sent.queue_held);
        store.log(&mut chat, &text("m", "Hello")).unwrap();
        assert_eq!(record(&store).rev, sent.rev, "what the agent says changes nothing a list shows");

        store.stop_session(&mut chat, StoppedBy::Person, false).unwrap();
        let stopped = record(&store);
        assert!(stopped.queue_held && stopped.untaken == Some(Vec::new()), "{stopped:?}");
    }
}
