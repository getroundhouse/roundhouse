use protocol::client::queue::{Queue, QueueCursor, QueueRow};
use protocol::model::{ChatId, ClientMessageId, QueuedPrompt};
use rusqlite::{OptionalExtension as _, Row, params};

use super::{ByColumn, Columns, OneValue, Scan, Store, StoreError, columns, json_at, required_json_at};

columns! {
    struct Queued { id, revision, prompt, source, compaction } then { position }
}

const QUEUED: &str = "FROM scheduled_prompts WHERE session_id = ? AND json_extract(disposition, '$.state') = 'queued'";

impl Store {
    pub(crate) fn prompt_queue(
        &self,
        scan: &Scan,
        chat: &ChatId,
        after: Option<&QueueCursor>,
    ) -> Result<Queue, StoreError> {
        let mut conn = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let tx = conn.transaction()?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id = ?)", [chat.as_str()], OneValue::read::<bool>)? {
            return Err(StoreError::ChatGone);
        }
        // Appends take the next position in the writer transaction. Edits leave it alone.
        let sql = format!("SELECT {} {QUEUED} AND position > ? ORDER BY position LIMIT ?", Queued::LIST);
        let mut query = tx.prepare_cached(&sql)?;
        let start = after.map_or(0, |cursor| cursor.position);
        let mut prompts = query.query(params![chat.as_str(), start, Queue::PAGE_SIZE])?;
        let mut rows = Vec::new();
        let mut next = None;
        while let Some(row) = prompts.next()? {
            scan.check()?;
            rows.push(QueueRow::from(&queued(row)?));
            if rows.len() == Queue::PAGE_SIZE {
                // Even the first prompt on the next page can be several megabytes.
                let position = row.at(Queued::at(0).position)?;
                let more = format!("SELECT EXISTS(SELECT 1 {QUEUED} AND position > ?)");
                if tx.query_row(&more, params![chat.as_str(), position], OneValue::read::<bool>)? {
                    next = Some(QueueCursor { position });
                }
            }
        }
        Ok(Queue { chat: chat.clone(), rows, next })
    }

    pub(crate) fn read_queued(
        &self,
        scan: &Scan,
        chat: &ChatId,
        id: &ClientMessageId,
        revision: u64,
    ) -> Result<QueuedPrompt, StoreError> {
        let conn = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let revision = i64::try_from(revision).map_err(|_| StoreError::QueuedRevisionGone)?;
        let sql = format!("SELECT {} {QUEUED} AND id = ? AND revision = ?", Queued::ROW);
        conn.prepare_cached(&sql)?
            .query_row(params![chat.as_str(), id.as_str(), revision], queued)
            .optional()?
            .ok_or(StoreError::QueuedRevisionGone)
    }
}

fn queued(row: &Row<'_>) -> rusqlite::Result<QueuedPrompt> {
    let c = Queued::at(0);
    Ok(QueuedPrompt {
        client_msg_id: row.at::<String>(c.id)?.into(),
        revision: row.at(c.revision)?,
        prompt: required_json_at(row, c.prompt)?,
        from: required_json_at(row, c.source)?,
        compaction: json_at(row, c.compaction)?,
    })
}

#[test]
fn a_page_and_an_editor_skip_the_bodies_of_other_prompts() {
    use hub_scheduling::Timing;
    use hub_scheduling::testing::submission;

    use super::Schedule;
    use super::tests::{store_with_chat, with_scan};

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let chat = ChatId::from("s");
    let mut schedule = Schedule::new(chat.clone());
    store.submit_prompt(&mut schedule, &submission("sent", Timing::Now)).unwrap();
    for n in 0..Queue::PAGE_SIZE {
        store.submit_prompt(&mut schedule, &submission(&format!("q{n}"), Timing::Later)).unwrap();
    }
    store.submit_prompt(&mut schedule, &submission("last", Timing::Later)).unwrap();
    store
        .holding_writes()
        .execute("UPDATE scheduled_prompts SET prompt = 'broken' WHERE id IN ('sent','last')", [])
        .unwrap();

    with_scan(|scan| {
        let head = store.prompt_queue(scan, &chat, None).unwrap();
        assert_eq!(head.rows.len(), Queue::PAGE_SIZE);
        assert!(store.prompt_queue(scan, &chat, Some(&head.next.unwrap())).is_err());
        let first = store.read_queued(scan, &chat, &"q0".into(), 0).unwrap();
        assert_eq!(first.prompt.text, "do q0");
        for (id, revision) in [("sent", 0), ("last", 1)] {
            assert!(matches!(
                store.read_queued(scan, &chat, &id.into(), revision),
                Err(StoreError::QueuedRevisionGone)
            ));
        }
    });
}
