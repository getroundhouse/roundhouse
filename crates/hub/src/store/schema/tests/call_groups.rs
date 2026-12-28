use protocol::client::reader::Document;
use protocol::client::window::Window;
use protocol::fixtures::events::command;
use protocol::model::{Seq, SessionId};

use super::super::before::BEFORE_CALL_GROUPS;
use super::earlier::{older_chat, record};
use crate::store::{Store, StoreError};

#[test]
fn an_upgrade_finds_the_calls_already_in_a_row() -> Result<(), StoreError> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.db");
    let chat = SessionId::from("s");
    let call = |n: usize| command(&format!("m{n}"), &format!("c{n}"), "make", None);
    {
        let bodies = [1, 2, 3].map(call);
        let mut db = older_chat(&path, BEFORE_CALL_GROUPS, bodies.len())?;
        let tx = db.transaction()?;
        record(&tx, &bodies, None)?;
        tx.commit()?;
    }

    let upgraded = Store::open(&path, &dir.path().join("backups"))?;

    let doc = Document { chat: chat.clone(), child: None };
    let calls = || {
        let read = upgraded.subscription_batch(&doc, Window::LATEST, Seq::default(), None).unwrap();
        read.groups.iter().map(|group| group.calls).collect::<Vec<_>>()
    };
    assert_eq!(calls(), [3]);
    upgraded.append(&chat, None, &call(4))?;
    assert_eq!(calls(), [4]);
    Ok(())
}
