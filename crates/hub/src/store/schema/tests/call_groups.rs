use protocol::client::reader::Document;
use protocol::client::window::Window;
use protocol::fixtures::events::command;
use protocol::model::{Seq, SessionId};
use rusqlite::params;

use super::super::before::BEFORE_CALL_GROUPS;
use super::earlier::older_chat;
use crate::store::events::backfill::rebuild;
use crate::store::{Store, StoreError};

#[test]
fn an_upgrade_finds_the_calls_already_in_a_row() -> Result<(), StoreError> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.db");
    let chat = SessionId::from("s");
    let call = |n: usize| command(&format!("m{n}"), &format!("c{n}"), "make", None);
    {
        let mut db = older_chat(&path, BEFORE_CALL_GROUPS, 3)?;
        let tx = db.transaction()?;
        for seq in 1..=3 {
            tx.execute(
                "INSERT INTO events(session_id,seq,place,kind,body,ts_ms) VALUES ('s',?1,?1,'assistant',?2,?1)",
                params![seq, serde_json::to_string(&call(seq))?],
            )?;
        }
        rebuild(&tx, &chat)?;
        tx.commit()?;
    }

    let upgraded = Store::open(&path, &dir.path().join("backups"))?;

    let doc = Document { chat: chat.clone(), child: None };
    let calls = || {
        let read = upgraded.subscription_batch(&doc, Window::LATEST, Seq::default(), None).unwrap();
        read.groups.iter().map(|group| group.calls).collect::<Vec<_>>()
    };
    assert_eq!(calls(), [3]);
    upgraded.append(&chat, None, &call(4), None, None, None)?;
    assert_eq!(calls(), [4]);
    Ok(())
}
