use super::super::before::BEFORE_SHARED_TITLE_CONTEXT;
use super::super::migrate_to;
use super::earlier::older_chat;
use crate::store::{OneValue, StoreError};

#[test]
fn each_chat_keeps_the_summary_from_its_latest_checked_turn_and_who_wrote_it() -> Result<(), StoreError> {
    let dir = tempfile::tempdir().unwrap();
    let mut db = older_chat(&dir.path().join("hub.db"), BEFORE_SHARED_TITLE_CONTEXT, 20)?;
    db.execute_batch(
        r#"INSERT INTO chats (id,workspace_id,status,created_at_ms,updated_at_ms,last_seq)
               VALUES ('t','w','idle',0,0,12);
           INSERT INTO chat_title_context (chat,agent,through,context) VALUES
               ('s','codex',20,'{"goal":"Review"}'),
               ('s','claude',5,'{"goal":"Plan"}'),
               ('t','claude',12,'{"goal":"Test"}'),
               ('t','codex',8,'{"goal":"Build"}');"#,
    )?;
    migrate_to(&mut db, None, BEFORE_SHARED_TITLE_CONTEXT + 1)?;
    assert_eq!(db.query_row("SELECT count(summary_seq) FROM chat_title_context", [], OneValue::read::<u64>)?, 0);
    let mut query = db
        .prepare("SELECT chat, agent, through, json_extract(context,'$.goal') FROM chat_title_context ORDER BY chat")?;
    let kept = query.query_map([], |row| row.try_into())?.collect::<Result<Vec<(String, String, u64, String)>, _>>()?;
    assert_eq!(
        kept,
        [("s".into(), "codex".into(), 20, "Review".into()), ("t".into(), "claude".into(), 12, "Test".into()),]
    );
    db.execute("DELETE FROM chats WHERE id='s'", [])?;
    assert_eq!(db.query_row("SELECT chat FROM chat_title_context", [], OneValue::read::<String>)?, "t");
    Ok(())
}
